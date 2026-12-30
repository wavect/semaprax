import { resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { flagsData } from "./dashboard-fixture.mjs";
import { start, stop } from "./fixture.mjs";

const flagsRoot = process.env.SEMAPRAX_FLAGS_ROOT;
const ticketsRoot = process.env.SEMAPRAX_TICKETS_ROOT;

test("pinned assets hydrate the rendered dashboard and support navigation", async ({ page }) => {
  test.skip(!flagsRoot, "set SEMAPRAX_FLAGS_ROOT to the flags projection");
  const fixture = await start(resolve(flagsRoot), flagsData, {
    renderDashboard: true, requireProjection: true, revalidateAssets: true, pinAssets: true,
  });
  const requests = [];
  page.on("request", request => requests.push(new URL(request.url()).pathname));
  try {
    await page.goto(fixture.baseURL);
    await expect(page.locator(".summary .big")).toHaveText("2");
    await expect(page.getByRole("link", { name: "Dashboard" })).toBeVisible();
    await expect(page.locator("#spx-reload")).toHaveCount(0);
    await page.waitForLoadState("networkidle");
    const assets = requests.filter(path => path.startsWith("/assets/"));
    expect(assets).toHaveLength(4);
    const paths = assets.map(path => /^\/assets\/([0-9a-f]{64})\/(app\.js|runtime\.js|schema\.js|style\.css)$/.exec(path));
    expect(paths.every(Boolean)).toBe(true);
    expect(new Set(paths.map(match => match[1])).size).toBe(1);
    expect(paths.map(match => match[2]).sort()).toEqual(["app.js", "runtime.js", "schema.js", "style.css"]);
    expect(requests).not.toContain("/api/~dashboard");
    await page.locator('nav a[href="#/flag"]').click();
    await expect(page).toHaveURL(/#\/flag$/);
    await expect(page.locator("tbody tr")).toHaveCount(3);
  } finally { await stop(fixture); }
});

test("stale pinned page offers reload without accessing the new API", async ({ page }) => {
  test.skip(!flagsRoot || !ticketsRoot, "set SEMAPRAX_FLAGS_ROOT and SEMAPRAX_TICKETS_ROOT");
  const old = await start(resolve(flagsRoot), flagsData, { renderDashboard: true, pinAssets: true });
  const current = await start(resolve(ticketsRoot), undefined, { pinAssets: true });
  try {
    const oldHtml = await (await page.request.get(old.baseURL)).text();
    const requests = [], responses = [];
    page.on("request", request => requests.push(new URL(request.url()).pathname));
    page.on("response", response => responses.push([new URL(response.url()).pathname, response.status()]));
    await page.route(current.baseURL, route => route.fulfill({ status: 200, contentType: "text/html", body: oldHtml }), { times: 1 });
    await page.goto(current.baseURL);
    await page.waitForLoadState("networkidle");
    expect(responses.some(([path, status]) => path.startsWith("/assets/") && status === 404)).toBe(true);
    expect(requests.filter(path => path.startsWith("/api/"))).toEqual([]);
    const reload = page.locator("#spx-reload");
    await expect(reload).toBeVisible();
    await expect(reload).toHaveText("Reload page");
    await expect(reload).toHaveAttribute("href", "/");
    await reload.click();
    await expect(page.locator("#spx-reload")).toHaveCount(0);
    await expect.poll(() => requests.some(path => path.startsWith("/api/"))).toBe(true);
    await expect(page.getByRole("link", { name: "Dashboard" })).toBeVisible();
  } finally {
    await stop(current);
    await stop(old);
  }
});
