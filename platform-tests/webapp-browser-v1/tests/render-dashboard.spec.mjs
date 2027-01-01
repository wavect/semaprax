import { resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

const root = process.env.SEMAPRAX_FLAGS_ROOT;
const title = "<img src=x onerror=alert(1)> & active flags";
const label = "Note <img src=x onerror=alert(1)> & details";

test("rendered dashboard is reused initially and refreshed after navigation", async ({ browser, page }) => {
  test.skip(!root, "set SEMAPRAX_FLAGS_ROOT to the flags.spx projection");
  const fixture = await start(resolve(root), undefined, { renderDashboard: true, requireProjection: true });
  const url = path => new URL(path, fixture.baseURL).href;
  const quiet = await browser.newContext({ javaScriptEnabled: false });
  try {
    const staticPage = await quiet.newPage();
    const staticApi = [];
    staticPage.on("request", request => { if (new URL(request.url()).pathname.startsWith("/api/")) staticApi.push(request.url()); });
    await staticPage.goto(url(""));
    await expect(staticPage.locator(".summary").getByRole("heading")).toHaveText(title);
    await expect(staticPage.locator(".summary img")).toHaveCount(0);
    await expect(staticPage.locator(".summary .big")).toHaveText("0");
    expect(staticApi).toEqual([]);

    let release;
    const blocked = new Promise(resolveBlocked => { release = resolveBlocked; });
    let intercepted;
    const scriptSeen = new Promise(resolveSeen => { intercepted = resolveSeen; });
    await page.route(url("app.js"), async route => { intercepted(); await blocked; await route.continue(); }, { times: 1 });
    const dashboards = [];
    page.on("request", request => {
      if (request.method() === "GET" && request.url() === url("api/~dashboard")) dashboards.push(request.url());
    });
    const opening = page.goto(url(""), { waitUntil: "domcontentloaded" });
    await scriptSeen;
    await expect(page.locator(".summary")).toHaveCount(1);
    await page.locator(".summary").evaluate(node => { window.originalSummary = node; });
    release();
    await opening;
    await expect(page.getByRole("link", { name: "Dashboard" })).toBeVisible();
    expect(await page.locator(".summary").evaluate(node => node === window.originalSummary)).toBe(true);
    await expect(page.locator(".summary").getByRole("heading")).toHaveText(title);
    expect(dashboards).toEqual([]);

    await page.goto(url("#/flag/new"));
    await page.getByRole("textbox", { name: label, exact: true }).fill("Flag 1");
    await page.getByRole("checkbox", { name: "Enabled", exact: true }).check();
    await page.getByRole("button", { name: "Create" }).click();
    await expect(page).toHaveURL(url("#/flag/1"));
    const refresh = page.waitForResponse(url("api/~dashboard"));
    await page.goto(url("#/"));
    expect((await refresh).status()).toBe(200);
    await expect(page.locator(".summary .big")).toHaveText("1");
    expect(dashboards).toHaveLength(1);

    const deep = await page.context().newPage();
    await deep.goto(url("#/flag/new"));
    await expect(deep.getByRole("textbox", { name: label, exact: true })).toBeVisible();
    await expect(deep.locator(".summary")).toHaveCount(0);
    await deep.close();
  } finally {
    await quiet.close();
    await stop(fixture);
  }
});
