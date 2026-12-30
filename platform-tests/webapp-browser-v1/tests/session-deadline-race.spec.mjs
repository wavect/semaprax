import { resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

const root = process.env.SEMAPRAX_WORKBOARD_ROOT;
const title = "Private deadline task";

async function setup(page, url) {
  const post = async (path, data) => {
    const seed = await page.request.get(url("api/session/csrf"));
    const response = await page.request.post(url("api/" + path), {
      data, headers: { "x-csrf-token": (await seed.json()).token },
    });
    expect(response.status()).toBe(path === "session" ? 200 : 201);
  };
  await post("member", { email: "owner@example.test", password: "workboard-passphrase", active: true, viewer: false });
  await post("session", { login: "owner@example.test", password: "workboard-passphrase" });
  await post("task", { title, points: 3, stage: "Open", review: "Open" });
  await page.clock.install({ time: new Date("2026-01-01T00:00:00Z") });
  await page.clock.pauseAt(new Date("2026-01-01T00:01:00Z"));
  await page.route(url("api/session"), async route => {
    const response = await route.fetch();
    const headers = { ...response.headers() };
    if (response.status() === 200) headers["x-semaprax-session-remaining-ms"] = "2000";
    await route.fulfill({ response, headers });
  });
}

for (const mode of ["csrf", "read", "initial read"]) {
  test("session deadline fences pending " + mode, async ({ page }) => {
    test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
    const fixture = await start(resolve(root));
    const url = path => new URL(path, fixture.baseURL).href;
    const task = url("api/task/1"), csrf = url("api/session/csrf");
    const requests = [];
    let release, seen;
    const held = new Promise(resolveHeld => { release = resolveHeld; });
    const ready = new Promise(resolveSeen => { seen = resolveSeen; });
    try {
      await setup(page, url);
      page.on("request", request => {
        if (request.url().startsWith(url("api/"))) requests.push([request.method(), request.url()]);
      });
      if (mode === "initial read") {
        await page.route(task, async route => {
          const response = await route.fetch();
          expect(response.status()).toBe(200);
          seen();
          await held;
          await route.fulfill({ response });
        }, { times: 1 });
        await page.goto(url("#/task/1"));
        await ready;
      } else {
        await page.goto(url(mode === "csrf" ? "#/task/1/edit" : "#/task"));
        if (mode === "csrf") {
          const input = page.getByLabel("Task title");
          await expect(input).toHaveValue(title);
          await input.fill("Unsaved private draft");
          await page.route(csrf, async route => {
            const response = await route.fetch();
            seen();
            await held;
            await route.fulfill({ response });
          }, { times: 1 });
          await page.getByRole("button", { name: "Save", exact: true }).click();
        } else {
          await expect(page.getByRole("heading", { name: "Task list" })).toBeVisible();
          await page.route(task, async route => {
            const response = await route.fetch();
            expect(response.status()).toBe(200);
            seen();
            await held;
            await route.fulfill({ response });
          }, { times: 1 });
          await page.evaluate(() => { location.hash = "#/task/1"; });
        }
        await ready;
      }
      const before = requests.length;
      const check = page.getByRole("button", { name: "Check session", exact: true });
      if (mode === "read") {
        await page.clock.runFor(2001);
        await expect(check).toBeVisible();
        await expect(page.locator("#main")).not.toContainText(title);
      } else {
        // Leave the timer pending. The response handler must notice that
        // the wall clock passed the deadline while this tab was asleep.
        await page.clock.setSystemTime(new Date("2026-01-01T00:01:03Z"));
        await expect(check).toHaveCount(0);
      }
      expect(requests.slice(before)).toEqual([]);
      const pendingResponse = page.waitForResponse(r => r.url() === (mode === "csrf" ? csrf : task));
      release();
      await (await pendingResponse).finished();
      await expect(page.locator("#main form")).toHaveCount(0);
      await expect(check).toBeVisible();
      await expect(page.locator("#main")).not.toContainText(title);
      expect(requests.filter(([method]) => !["GET", "HEAD"].includes(method))).toEqual([]);
      expect(requests.slice(before)).toEqual([]);
    } finally {
      release();
      await stop(fixture);
    }
  });
}
