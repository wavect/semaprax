import { resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

test("check the surviving session after a server restart before explicitly signing out again", async ({ page }) => {
  const root = process.env.SEMAPRAX_WORKBOARD_ROOT;
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  let fixture = await start(resolve(root), undefined, { restartable: true });
  const { baseURL } = fixture;
  const url = path => new URL(path, baseURL).href;
  const session = url("api/session"), pin = "x-semaprax-session";
  const email = "owner@example.test", password = "workboard-passphrase";
  const signOut = page.getByRole("button", { name: "Sign out", exact: true });
  const observe = method => page.waitForResponse(r => r.url() === session && r.request().method() === method);
  const post = async (path, data, status) => {
    const csrf = await page.request.get(session + "/csrf");
    expect(csrf.status()).toBe(200);
    const response = await page.request.post(url(path), {
      headers: { "x-csrf-token": (await csrf.json()).token }, data,
    });
    expect(response.status()).toBe(status);
  };
  try {
    await post("api/member", { email, password, active: true, viewer: false }, 201);
    await post("api/session", { login: email, password }, 200);
    const [opened] = await Promise.all([observe("GET"), page.goto(url("#/task"))]);
    const oldPin = opened.headers()[pin];
    expect(oldPin).toMatch(/^[a-f0-9]{64}$/);
    await expect(page.locator("#who")).toContainText(email);

    // Keep the tab and cookie. Only the server's process-local session pin changes.
    fixture = await fixture.restart();
    expect(fixture.baseURL).toBe(baseURL);
    const requests = [];
    page.on("request", r => requests.push([r.method(), r.url()]));
    const [refused] = await Promise.all([observe("DELETE"), signOut.click()]);
    expect(refused.request().headers()[pin]).toBe(oldPin);
    expect(refused.status()).toBe(401);
    await expect(page.getByRole("alert")).toContainText("Sign-out not confirmed");
    await expect(page.locator("#who")).toBeEmpty();
    await expect(page.locator("#nav")).toBeEmpty();
    await expect(page.getByRole("button", { name: "Sign in", exact: true })).toHaveCount(0);

    const check = page.getByRole("button", { name: "Check session", exact: true });
    const before = requests.length;
    const [current] = await Promise.all([observe("GET"), check.click()]);
    expect(current.status()).toBe(200);
    expect((await current.json()).email).toBe(email);
    const freshPin = current.headers()[pin];
    expect(freshPin).toMatch(/^[a-f0-9]{64}$/);
    expect(freshPin).not.toBe(oldPin);
    await expect(page.locator("#who")).toContainText(email);
    await expect(signOut).toBeVisible();
    expect(requests.slice(before)).toContainEqual(["GET", session]);
    expect(requests.filter(([method]) => method !== "GET")).toEqual([["DELETE", session]]);

    const [revoked] = await Promise.all([observe("DELETE"), signOut.click()]);
    expect(revoked.request().headers()[pin]).toBe(freshPin);
    expect(revoked.status()).toBe(204);
    await expect(page.getByRole("heading", { name: /Sign in to/ })).toBeVisible();
    expect((await page.request.get(session)).status()).toBe(401);
    expect(requests.filter(([method]) => method !== "GET")).toEqual([["DELETE", session], ["DELETE", session]]);
  } finally { await stop(fixture); }
});
