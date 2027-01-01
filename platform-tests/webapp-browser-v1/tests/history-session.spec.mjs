import { resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

const owner = "owner@example.test", viewer = "viewer@example.test", password = "workboard-passphrase";
const pin = "x-semaprax-session";

async function openWorkboard(page, check) {
  const root = process.env.SEMAPRAX_WORKBOARD_ROOT;
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const fixture = await start(resolve(root));
  const url = path => new URL(path, fixture.baseURL).href;
  const session = url("api/session"), list = url("api/task/window?page=1");
  const route = url("#/task");
  const reads = [], writes = [], errors = [];
  const heading = page.getByRole("heading", { name: "Task list", exact: true });
  const who = page.locator("#who");
  const show = persisted => page.evaluate(value => {
    window.dispatchEvent(new PageTransitionEvent("pageshow", { persisted: value }));
  }, persisted);
  const hide = async () => {
    // Capture the DOM inside the dispatch task, before any asynchronous cleanup.
    const counts = await page.evaluate(() => {
      window.dispatchEvent(new PageTransitionEvent("pagehide", { persisted: true }));
      return ["#who", "#nav", "#main"].map(selector => document.querySelector(selector).childNodes.length);
    });
    expect(counts).toEqual([0, 0, 0]);
  };
  const mutate = async (method, path, status, data, headers = {}) => {
    const csrf = await page.request.get(session + "/csrf");
    expect(csrf.status()).toBe(200);
    const res = await page.request.fetch(url(path), {
      method, headers: { ...headers, "x-csrf-token": (await csrf.json()).token }, data,
    });
    expect(res.status()).toBe(status);
  };
  const login = email => mutate("POST", "api/session", 200, { login: email, password });
  const restore = async email => {
    const [response] = await Promise.all([
      page.waitForResponse(r => r.url() === session && r.request().method() === "GET"),
      show(true),
    ]);
    expect(response.status()).toBe(email ? 200 : 401);
    if (email) {
      expect((await response.json()).email).toBe(email);
      await expect(who).toContainText(email);
      await expect(heading).toBeVisible();
      expect(reads.map(r => r.url())).toEqual([session, list]);
      const current = response.headers()[pin];
      expect(current).toMatch(/^[a-f0-9]{64}$/);
      expect(reads[1].headers()[pin]).toBe(current);
    } else {
      await expect(page.getByRole("heading", { name: /Sign in to/ })).toBeVisible();
      await expect(who).toBeEmpty();
      await expect(page.locator("#nav")).toBeEmpty();
      expect(reads.map(r => r.url())).toEqual([session]);
    }
    await expect(page).toHaveURL(route);
    reads.length = 0;
    return response.headers()[pin];
  };
  try {
    await mutate("POST", "api/member", 201, { email: owner, password, active: true, viewer: false });
    await login(owner);
    await mutate("POST", "api/member", 201, { email: viewer, password, active: true, viewer: true });
    page.on("pageerror", error => errors.push(error.message));
    await page.goto(route);
    await expect(heading).toBeVisible();
    await expect(who).toContainText(owner);
    page.on("request", r => {
      if (r.method() !== "GET") writes.push(r.url());
      else if (r.url().startsWith(url("api/"))) reads.push(r);
    });
    await check({ session, show, hide, restore, login, mutate, reads, who });
    expect(writes).toEqual([]);
    expect(errors).toEqual([]);
  } finally { await stop(fixture); }
}

test("persisted history restores the current Workboard session and rechecks revocation", async ({ page }) => {
  await openWorkboard(page, async ({ show, hide, restore, login, mutate, who }) => {
    // APIRequestContext shares cookies with the page, like a second tab.
    await login(viewer);
    await show(false);
    await expect(who).toContainText(owner);
    await hide();
    const current = await restore(viewer);
    await expect(page.getByRole("link", { name: "+ New Task" })).toHaveCount(0);

    await hide();
    // Bound DELETE leaves the stale cookie in place while revoking it at the server.
    await mutate("DELETE", "api/session", 204, undefined, { [pin]: current });
    await restore(null);
  });
});

test("persisted pagehide cancels a sign-out waiting for CSRF before DELETE", async ({ page }) => {
  await openWorkboard(page, async ({ session, hide, restore, reads }) => {
    const csrf = session + "/csrf";
    const pending = Promise.withResolvers();
    await page.route(csrf, route => pending.resolve(route), { times: 1 });
    await page.getByRole("button", { name: "Sign out", exact: true }).click();
    const route = await pending.promise;
    const seed = await route.fetch();
    expect(seed.status()).toBe(200);
    expect(reads.splice(0).map(r => r.url())).toEqual([csrf]);
    await hide();

    // Complete the original exchange while hidden. The valid token must
    // never allow the abandoned sign-out to cross the write boundary.
    const received = page.waitForResponse(csrf);
    await route.fulfill({ response: seed });
    await (await received).finished();
    await restore(owner);
    expect((await page.request.get(session)).status()).toBe(200);
  });
});
