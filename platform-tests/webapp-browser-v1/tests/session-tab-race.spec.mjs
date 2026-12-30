import { resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

const root = process.env.SEMAPRAX_WORKBOARD_ROOT;

test("sibling sign-out invalidates pending writes and reads", async ({ page }) => {
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const fixture = await start(resolve(root));
  const url = path => new URL(path, fixture.baseURL).href;
  const session = url("api/session"), csrf = url("api/session/csrf"), task = url("api/task/1");
  const other = await page.context().newPage();
  const reading = await page.context().newPage();
  let releaseWrite, releaseRead;
  const heldWrite = new Promise(resolveHeld => { releaseWrite = resolveHeld; });
  const heldRead = new Promise(resolveHeld => { releaseRead = resolveHeld; });
  let writeSeen, readSeen;
  const writeReady = new Promise(resolveSeen => { writeSeen = resolveSeen; });
  const readReady = new Promise(resolveSeen => { readSeen = resolveSeen; });
  const mutations = [];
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
    for (const tab of [page, other, reading]) {
      await tab.goto(url("#/task/1"));
      await expect(tab.locator(".view-title")).toHaveText("Private task");
    }
    page.on("request", request => {
      if (request.url().startsWith(url("api/")) && !["GET", "HEAD"].includes(request.method()))
        mutations.push([request.method(), request.url()]);
    });
    await page.route(csrf, async route => {
      const response = await route.fetch();
      writeSeen();
      await heldWrite;
      await route.fulfill({ response });
    }, { times: 1 });
    await reading.route(task, async route => {
      const response = await route.fetch();
      expect(response.status()).toBe(200);
      readSeen();
      await heldRead;
      await route.fulfill({ response });
    }, { times: 1 });
    await reading.evaluate(() => { location.hash = "#/task"; });
    await expect(reading.getByRole("heading", { name: "Task list" })).toBeVisible();
    await reading.evaluate(() => { location.hash = "#/task/1"; });
    await readReady;
    await page.getByRole("button", { name: "Sign out", exact: true }).click();
    await writeReady;
    const logout = other.waitForResponse(response => response.url() === session && response.request().method() === "DELETE");
    await other.getByRole("button", { name: "Sign out", exact: true }).click();
    expect((await logout).status()).toBe(204);
    const check = page.getByRole("button", { name: "Check session", exact: true });
    await expect(check).toBeVisible();
    const readNotice = reading.getByRole("button", { name: "Check session", exact: true });
    await expect(readNotice).toBeVisible();
    await expect(page.locator("#who")).toBeEmpty();
    await expect(page.locator("#nav")).toBeEmpty();
    await expect(page.locator(".view-title")).toHaveCount(0);
    await expect(reading.locator(".view-title")).toHaveCount(0);
    const releasedCsrf = page.waitForResponse(response => response.url() === csrf);
    const releasedTask = reading.waitForResponse(response => response.url() === task);
    releaseRead();
    releaseWrite();
    await Promise.all([releasedCsrf, releasedTask]);
    await expect(reading.locator(".view-title")).toHaveCount(0);
    const checked = page.waitForResponse(response => response.url() === session && response.request().method() === "GET");
    await check.click();
    expect((await checked).status()).toBe(401);
    await expect(page.getByRole("heading", { name: /Sign in to/ })).toBeVisible();
    await expect(readNotice).toBeVisible();
    expect(mutations).toEqual([]);
    await expect(reading.locator("#main")).not.toContainText("Private task");
  } finally {
    releaseWrite();
    releaseRead();
    await other.close();
    await reading.close();
    await stop(fixture);
  }
});
