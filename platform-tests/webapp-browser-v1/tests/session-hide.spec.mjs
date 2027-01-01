import { resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

const root = process.env.SEMAPRAX_WORKBOARD_ROOT;
const email = "owner@example.test", password = "workboard-passphrase";

async function post(page, url, path, data, status) {
  const seed = await page.request.get(url("api/session/csrf"));
  expect(seed.status()).toBe(200);
  const response = await page.request.post(url("api/" + path), {
    data, headers: { "x-csrf-token": (await seed.json()).token },
  });
  expect(response.status()).toBe(status);
}

async function visibility(page, hidden) {
  await page.evaluate(value => {
    Object.defineProperty(document, "hidden", { configurable: true, get: () => value });
    document.dispatchEvent(new Event("visibilitychange"));
  }, hidden);
}

for (const enabled of [false, true]) {
  test("Workboard " + (enabled ? "clears" : "retains") + " a draft when hidden", async ({ page }) => {
    test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
    const fixture = await start(resolve(root), undefined, { clearOnHide: enabled });
    const url = path => new URL(path, fixture.baseURL).href;
    try {
      await post(page, url, "member", { email, password, active: true, viewer: false }, 201);
      await post(page, url, "session", { login: email, password }, 200);
      const discovery = page.waitForResponse(r => r.url() === url("api/session") && r.request().method() === "GET");
      await page.goto(url("#/member/1/edit"));
      const response = await discovery;
      expect(response.status()).toBe(200);
      expect(response.headers()["x-semaprax-clear-on-hide"]).toBe(enabled ? "1" : undefined);
      const secret = page.getByLabel("password", { exact: true });
      await expect(secret).toBeVisible();
      await secret.fill("draft-replacement-passphrase");
      const original = await secret.elementHandle();
      const requests = [];
      page.on("request", r => { if (r.url().startsWith(url("api/"))) requests.push([r.method(), r.url()]); });
      await visibility(page, true);
      if (enabled) {
        await expect(page.locator("#who")).toBeEmpty();
        await expect(page.locator("#nav")).toBeEmpty();
        await expect(page.locator("#main form")).toHaveCount(0);
        await expect(page.locator("#main")).not.toContainText(email);
        expect(await original.evaluate(node => node.value)).toBe("");
        const check = page.getByRole("button", { name: "Check session", exact: true });
        await expect(check).toBeVisible();
        await visibility(page, false);
        expect(requests).toEqual([]);
        const checked = page.waitForResponse(r => r.url() === url("api/session") && r.request().method() === "GET");
        await check.click();
        expect((await checked).status()).toBe(200);
        await expect(page.getByRole("button", { name: "Save", exact: true })).toBeVisible();
        await expect(page.getByLabel("password", { exact: true })).toHaveValue("");
        expect(requests.every(([method]) => method === "GET")).toBe(true);
      } else {
        await expect(secret).toHaveValue("draft-replacement-passphrase");
        await expect(page.getByRole("button", { name: "Save", exact: true })).toBeVisible();
        await expect(page.getByRole("button", { name: "Check session", exact: true })).toHaveCount(0);
        await visibility(page, false);
        expect(requests).toEqual([]);
      }
    } finally { await stop(fixture); }
  });
}

test("Workboard covers setup and signed-out forms and keeps the policy on later reads", async ({ page }) => {
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const fixture = await start(resolve(root), undefined, { clearOnHide: true });
  const url = path => new URL(path, fixture.baseURL).href;
  const header = "x-semaprax-clear-on-hide";
  try {
    const setup = await page.request.get(url("api/session"));
    expect(await setup.json()).toEqual({ setup: true });
    expect(setup.headers()[header]).toBe("1");
    expect((await page.request.get(url("api/session/csrf"))).headers()[header]).toBeUndefined();
    await post(page, url, "member", { email, password, active: true, viewer: false }, 201);
    const discovery = page.waitForResponse(r => r.url() === url("api/session"));
    await page.goto(url("#/task"));
    const denied = await discovery;
    expect(denied.status()).toBe(401);
    expect(denied.headers()[header]).toBe("1");
    const secret = page.getByLabel("password", { exact: true });
    await secret.fill("unsent-secret");
    const original = await secret.elementHandle();
    await visibility(page, true);
    expect(await original.evaluate(node => node.value)).toBe("");
    await expect(secret).toHaveCount(0);
    await visibility(page, false);
    await page.route(url("api/session"), async route => {
      const response = await route.fetch();
      const headers = response.headers();
      delete headers[header];
      await route.fulfill({ response, headers });
    }, { times: 1 });
    const check = page.getByRole("button", { name: "Check session", exact: true });
    const stripped = page.waitForResponse(r => r.url() === url("api/session"));
    await check.click();
    expect((await stripped).headers()[header]).toBeUndefined();
    await expect(secret).toHaveValue("");
    await secret.fill("another-secret");
    await visibility(page, true);
    await expect(secret).toHaveCount(0);
    await expect(check).toBeVisible();
  } finally { await stop(fixture); }
});

test("Workboard blocks late row data, background navigation and history restore until review", async ({ page }) => {
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const fixture = await start(resolve(root), undefined, { clearOnHide: true });
  const url = path => new URL(path, fixture.baseURL).href;
  const detail = url("api/task/1");
  let release, seen;
  const hold = new Promise(done => { release = done; });
  const waiting = new Promise(done => { seen = done; });
  try {
    await post(page, url, "member", { email, password, active: true, viewer: false }, 201);
    await post(page, url, "session", { login: email, password }, 200);
    await post(page, url, "task", { title: "Hidden draft", points: 3, stage: "Open", review: "Open" }, 201);
    await page.route(detail, async route => {
      const response = await route.fetch();
      expect(response.status()).toBe(200);
      seen();
      await hold;
      await route.fulfill({ response });
    }, { times: 1 });
    await page.goto(url("#/task/1"));
    await waiting;
    const calls = [];
    page.on("request", r => { if (r.url().startsWith(url("api/"))) calls.push([r.method(), r.url()]); });
    await visibility(page, true);
    const check = page.getByRole("button", { name: "Check session", exact: true });
    await expect(check).toBeVisible();
    await check.evaluate(button => button.click());
    await page.evaluate(() => new Promise(resolve => {
      window.addEventListener("hashchange", () => resolve(), { once: true });
      location.hash = "#/member/1/edit";
    }));
    const late = page.waitForResponse(r => r.url() === detail);
    release();
    await (await late).finished();
    await visibility(page, false);
    await expect(check).toBeVisible();
    await expect(page.locator("#main")).not.toContainText("Hidden draft");
    await expect(page.locator("#who")).toBeEmpty();
    expect(calls).toEqual([]);
    await check.click();
    await expect(page.getByLabel("email")).toHaveValue(email);
    expect(calls[0]).toEqual(["GET", url("api/session")]);
    expect(calls.every(([method]) => method === "GET")).toBe(true);
    calls.length = 0;
    await page.evaluate(() => {
      for (const event of ["pagehide", "pageshow"])
        window.dispatchEvent(new PageTransitionEvent(event, { persisted: true }));
    });
    await expect(check).toBeVisible();
    await expect(page.locator("#nav")).toBeEmpty();
    expect(calls).toEqual([]);
  } finally { release(); await stop(fixture); }
});
