import { resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

const root = process.env.SEMAPRAX_WORKBOARD_ROOT;
const email = "owner@example.test", password = "workboard-passphrase";

async function signedIn(page, fixture) {
  const url = path => new URL(path, fixture.baseURL).href;
  async function post(path, body) {
    const csrf = await page.request.get(url("api/session/csrf"));
    const response = await page.request.post(url(path), {
      headers: { "x-csrf-token": (await csrf.json()).token }, data: body,
    });
    return response;
  }
  expect((await post("api/member", { email, password, active: true, viewer: false })).status()).toBe(201);
  expect((await post("api/session", { login: email, password })).status()).toBe(200);
  return url;
}

test("Workboard expires local private state and explicitly rediscovers the session", async ({ page }) => {
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const fixture = await start(resolve(root), undefined, { selfServicePassword: true });
  try {
    const url = await signedIn(page, fixture);
    const session = url("api/session"), reads = [], errors = [];
    let replies = 0;
    await page.route(session, async route => {
      if (route.request().method() !== "GET") return route.continue();
      const response = await route.fetch();
      expect(response.status()).toBe(200);
      const remaining = ["1000", "5000", "10000"][replies++] ?? "10000";
      await route.fulfill({ response, headers: { ...response.headers(), "x-semaprax-session-remaining-ms": remaining } });
    });
    page.on("request", request => {
      if (request.url().startsWith(url("api/"))) reads.push([request.method(), request.url()]);
    });
    page.on("pageerror", error => errors.push(error.message));
    await page.clock.install({ time: new Date("2026-01-01T00:00:00Z") });
    await page.clock.pauseAt(new Date("2026-01-01T00:01:00Z"));
    await page.goto(url("#/~sessions"));
    await expect(page.locator("#who")).toContainText(email);
    await expect(page.getByLabel("Current password", { exact: true })).toBeVisible();
    await page.clock.runFor(400);
    // Force a new discovery while the first deadline is pending.
    await page.evaluate(() => {
      const channel = new BroadcastChannel("semaprax.webapp.session.v1");
      channel.postMessage("changed");
      channel.close();
    });
    const check = page.getByRole("button", { name: "Check session", exact: true });
    await expect(check).toBeVisible();
    const [fresh] = await Promise.all([page.waitForResponse(session), check.click()]);
    expect(fresh.request().method()).toBe("GET");
    await expect(page.locator("#who")).toContainText(email);
    await page.clock.runFor(700); // Cross the first, superseded deadline.
    await expect(page.locator("#who")).toContainText(email);
    const field = page.getByLabel("Current password", { exact: true });
    await field.fill("private password draft");
    await field.evaluate(input => { window.oldPasswordInput = input; });
    const beforeExpiry = reads.length;
    await page.clock.runFor(4300);
    await expect(check).toBeVisible();
    await expect(page.locator("#who")).toBeEmpty();
    await expect(page.locator("#nav")).toBeEmpty();
    await expect(page.getByLabel("Current password", { exact: true })).toHaveCount(0);
    expect(await page.evaluate(() => window.oldPasswordInput.value)).toBe("");
    expect(reads.slice(beforeExpiry)).toEqual([]);
    const beforeReview = reads.length;
    const [recovered] = await Promise.all([page.waitForResponse(session), check.click()]);
    expect(recovered.request().method()).toBe("GET");
    expect(recovered.status()).toBe(200);
    await expect(page.locator("#who")).toContainText(email);
    expect(reads.slice(beforeReview).every(([method]) => method === "GET")).toBe(true);
    await page.clock.runFor(1001);
    await expect(page.locator("#who")).toContainText(email);
    // Advance the wall clock without firing timers, as on a sleeping tab.
    const beforeFocus = reads.length;
    await page.clock.setSystemTime(new Date("2026-01-01T00:02:00Z"));
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await expect(check).toBeVisible();
    await expect(page.locator("#who")).toBeEmpty();
    expect(reads.slice(beforeFocus)).toEqual([]);
    expect(errors).toEqual([]);
  } finally { await stop(fixture); }
});

for (const [label, value] of [["missing", null], ["malformed", "1x"], ["too large", "28800001"], ["zero", "0"], ["leading zero", "012"]]) {
  test(`Workboard refuses ${label} signed-in session lifetime`, async ({ page }) => {
    test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
    const fixture = await start(resolve(root), undefined, { selfServicePassword: true });
    try {
      const url = await signedIn(page, fixture);
      await page.route(url("api/session"), async route => {
        const response = await route.fetch();
        expect(response.status()).toBe(200);
        const headers = { ...response.headers() };
        delete headers["x-semaprax-session-remaining-ms"];
        if (value !== null) headers["x-semaprax-session-remaining-ms"] = value;
        await route.fulfill({ response, headers });
      }, { times: 1 });
      await page.goto(url("#/task/new"));
      await expect(page.getByRole("alert")).toContainText("Cannot reach the server");
      await expect(page.locator("#who")).toBeEmpty();
      await expect(page.locator("#nav")).toBeEmpty();
      await expect(page.locator("#main form")).toHaveCount(0);
    } finally { await stop(fixture); }
  });
}

test("time spent waiting for discovery counts before the first private read", async ({ page }) => {
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const fixture = await start(resolve(root));
  try {
    const url = await signedIn(page, fixture);
    const session = url("api/session"), requests = [];
    await page.clock.install({ time: new Date("2026-01-01T00:00:00Z") });
    await page.clock.pauseAt(new Date("2026-01-01T00:01:00Z"));
    await page.route(session, async route => {
      const response = await route.fetch();
      expect(response.status()).toBe(200);
      await page.clock.runFor(500);
      await route.fulfill({ response, headers: { ...response.headers(), "x-semaprax-session-remaining-ms": "500" } });
    });
    page.on("request", request => {
      if (request.url().startsWith(url("api/"))) requests.push([request.method(), request.url()]);
    });
    await page.goto(url("#/task"));
    await expect(page.getByRole("button", { name: "Check session", exact: true })).toBeVisible();
    await expect(page.locator("#who")).toBeEmpty();
    expect(requests).toEqual([["GET", session]]);
  } finally { await stop(fixture); }
});
