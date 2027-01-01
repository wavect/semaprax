import { resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

test("Workboard tabs review session changes without automatic requests", async ({ page }) => {
  const root = process.env.SEMAPRAX_WORKBOARD_ROOT;
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const fixture = await start(resolve(root));
  const url = path => new URL(path, fixture.baseURL).href;
  const session = url("api/session");
  const email = "owner@example.test", password = "workboard-passphrase";
  const check = tab => tab.getByRole("button", { name: "Check session", exact: true });
  const signIn = tab => tab.getByRole("button", { name: "Sign in", exact: true });
  const errors = [], reads = [];
  const other = await page.context().newPage();
  const observer = await page.context().newPage();
  try {
    const csrf = await page.request.get(url("api/session/csrf"));
    const created = await page.request.post(url("api/member"), {
      headers: { "x-csrf-token": (await csrf.json()).token },
      data: { email, password, active: true, viewer: false },
    });
    expect(created.status()).toBe(201);
    await page.goto(url("#/task"));
    await page.getByLabel("email", { exact: true }).fill(email);
    await page.getByLabel("password", { exact: true }).fill(password);
    await signIn(page).click();
    await expect(page.getByRole("button", { name: "Sign out", exact: true })).toBeVisible();
    await other.goto(url("#/task/new"));
    await expect(other.locator("#main form")).toBeVisible();
    await expect(other.locator("#who")).toContainText(email);
    await observer.goto(url("#/"));
    await observer.evaluate(() => {
      window.sessionMessages = [];
      window.sessionObserver = new BroadcastChannel("semaprax.webapp.session.v1");
      window.sessionObserver.onmessage = event => window.sessionMessages.push(event.data);
    });
    other.on("pageerror", error => errors.push(error.message));
    other.on("request", request => {
      if (request.url().startsWith(url("api/"))) reads.push([request.method(), request.url()]);
    });

    const beforeSignOut = reads.length;
    await page.getByRole("button", { name: "Sign out", exact: true }).click();
    await expect(check(other)).toBeVisible();
    await expect(other.locator("#who")).toBeEmpty();
    await expect(other.locator("#nav")).toBeEmpty();
    await expect(other.locator("#main form")).toHaveCount(0);
    expect(reads.slice(beforeSignOut)).toEqual([]);
    await expect.poll(() => observer.evaluate(() => window.sessionMessages)).toEqual(["changed"]);
    const beforeReview = reads.length;
    const [review] = await Promise.all([
      other.waitForResponse(r => r.url() === session && r.request().method() === "GET"),
      check(other).click(),
    ]);
    expect(review.status()).toBe(401);
    await expect(signIn(other)).toBeVisible();
    expect(reads.slice(beforeReview)).toContainEqual(["GET", session]);
    expect(reads.slice(beforeReview).every(([method]) => method === "GET")).toBe(true);

    await expect(signIn(page)).toBeVisible();
    await page.getByLabel("email", { exact: true }).fill(email);
    await page.getByLabel("password", { exact: true }).fill("wrong-password");
    const beforeFailure = reads.length;
    const [denied] = await Promise.all([
      page.waitForResponse(r => r.url() === session && r.request().method() === "POST"),
      signIn(page).click(),
    ]);
    expect(denied.status()).toBe(401);
    await expect(signIn(other)).toBeVisible();
    await expect(check(other)).toHaveCount(0);
    expect(reads.slice(beforeFailure)).toEqual([]);
    expect(await observer.evaluate(() => window.sessionMessages)).toEqual(["changed"]);

    await page.getByLabel("password", { exact: true }).fill(password);
    const beforeLogin = reads.length;
    await signIn(page).click();
    await expect(page.getByRole("button", { name: "Sign out", exact: true })).toBeVisible();
    await expect(check(other)).toBeVisible();
    expect(reads.slice(beforeLogin)).toEqual([]);
    await expect.poll(() => observer.evaluate(() => window.sessionMessages)).toEqual(["changed", "changed"]);
    const beforeRecovery = reads.length;
    const [recovered] = await Promise.all([
      other.waitForResponse(r => r.url() === session && r.request().method() === "GET"),
      check(other).click(),
    ]);
    expect(recovered.status()).toBe(200);
    await expect(other.locator("#who")).toContainText(email);
    expect(reads.slice(beforeRecovery)).toContainEqual(["GET", session]);
    expect(reads.slice(beforeRecovery).every(([method]) => method === "GET")).toBe(true);
    expect(errors).toEqual([]);
  } finally {
    await observer.close();
    await other.close();
    await stop(fixture);
  }
});
