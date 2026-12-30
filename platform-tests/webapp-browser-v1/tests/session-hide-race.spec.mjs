import { resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

const root = process.env.SEMAPRAX_WORKBOARD_ROOT;

async function visibility(page, hidden) {
  await page.evaluate(value => {
    window.__testHidden = value;
    document.dispatchEvent(new Event("visibilitychange"));
  }, hidden);
}

test("hiding clears pending session discovery and writes", async ({ page }) => {
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const fixture = await start(resolve(root), undefined, { clearOnHide: true });
  const url = path => new URL(path, fixture.baseURL).href;
  const session = url("api/session"), csrf = url("api/session/csrf");
  let releaseSession = () => {}, releaseCsrf = () => {};
  try {
    const post = async (path, data) => {
      const seed = await page.request.get(csrf);
      const result = await page.request.post(url(path), {
        headers: { "x-csrf-token": (await seed.json()).token }, data,
      });
      expect(result.status()).toBe(path === "api/session" ? 200 : 201);
    };
    await post("api/member", { email: "owner@example.test", active: true, viewer: false, password: "workboard-passphrase" });
    await post("api/session", { login: "owner@example.test", password: "workboard-passphrase" });
    await post("api/task", { title: "Private task", points: 3, stage: "Open", review: "Open" });
    await page.addInitScript(() => {
      window.__testHidden = false;
      Object.defineProperty(document, "hidden", { configurable: true, get: () => window.__testHidden });
    });
    let sessionSeen;
    const sessionReady = new Promise(resolveSeen => { sessionSeen = resolveSeen; });
    const heldSession = new Promise(resolveHeld => { releaseSession = resolveHeld; });
    await page.route(session, async route => {
      const response = await route.fetch();
      sessionSeen();
      await heldSession;
      await route.fulfill({ response });
    }, { times: 1 });
    await page.goto(url("#/task/1"));
    await sessionReady;
    await visibility(page, true);
    await visibility(page, false);
    const check = page.getByRole("button", { name: "Check session", exact: true });
    // The policy is still in the held response. Discovery must wait.
    await expect(page.locator("#who")).toBeEmpty();
    const oldSession = page.waitForResponse(response => response.url() === session);
    releaseSession();
    await oldSession;
    await expect(check).toBeVisible();
    await expect(page.locator("#who")).toBeEmpty();
    await expect(page.locator("#nav")).toBeEmpty();
    await expect(page.locator("#main")).not.toContainText("Private task");
    const checked = page.waitForResponse(response => response.url() === session && response.request().method() === "GET");
    await check.click();
    expect((await checked).status()).toBe(200);
    await expect(page.locator(".view-title")).toHaveText("Private task");

    const mutations = [];
    page.on("request", request => {
      if (request.url().startsWith(url("api/")) && !["GET", "HEAD"].includes(request.method()))
        mutations.push([request.method(), request.url()]);
    });
    let csrfSeen;
    const csrfReady = new Promise(resolveSeen => { csrfSeen = resolveSeen; });
    const heldCsrf = new Promise(resolveHeld => { releaseCsrf = resolveHeld; });
    await page.route(csrf, async route => {
      const response = await route.fetch();
      csrfSeen();
      await heldCsrf;
      await route.fulfill({ response });
    }, { times: 1 });
    await page.getByRole("button", { name: "Sign out", exact: true }).click();
    await csrfReady;
    await visibility(page, true);
    await visibility(page, false);
    await expect(check).toBeVisible();
    const oldCsrf = page.waitForResponse(response => response.url() === csrf);
    releaseCsrf();
    await oldCsrf;
    await expect(page.locator("#who")).toBeEmpty();
    await expect(page.locator("#nav")).toBeEmpty();
    await expect(page.locator("#main")).not.toContainText("Private task");
    const rechecked = page.waitForResponse(response => response.url() === session && response.request().method() === "GET");
    await check.click();
    expect((await rechecked).status()).toBe(200);
    await expect(page.locator(".view-title")).toHaveText("Private task");
    expect(mutations).toEqual([]);
  } finally {
    releaseSession();
    releaseCsrf();
    await stop(fixture);
  }
});
