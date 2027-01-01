import { resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

test("Workboard checks an uncertain sign-in without replaying credentials", async ({ page }) => {
  const root = process.env.SEMAPRAX_WORKBOARD_ROOT;
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const fixture = await start(resolve(root));
  const url = path => new URL(path, fixture.baseURL).href;
  const session = url("api/session"), csrf = session + "/csrf";
  const email = "owner@example.test", password = "workboard-passphrase";
  const login = page.getByLabel("email", { exact: true });
  const secret = page.getByLabel("password", { exact: true });
  const submit = page.getByRole("button", { name: "Sign in", exact: true });
  const check = page.getByRole("button", { name: "Check session", exact: true });
  const alert = page.getByRole("alert");
  const requests = [], errors = [];
  const writes = () => requests.filter(([method]) => method !== "GET");
  const observe = method => page.waitForResponse(r => r.url() === session && r.request().method() === method);
  async function signIn(value) {
    await login.fill(email);
    await secret.fill(value);
    await submit.click();
  }
  async function uncertain(startIndex) {
    await expect(alert).toContainText("Sign-in not confirmed");
    await expect(check).toBeVisible();
    await expect(page.locator("#who")).toBeEmpty();
    await expect(page.locator("#nav")).toBeEmpty();
    await expect(login).toHaveCount(0);
    await expect(secret).toHaveCount(0);
    await expect(submit).toHaveCount(0);
    expect(requests.slice(startIndex)).toEqual([["GET", csrf], ["POST", session]]);
    const before = requests.length;
    const [response] = await Promise.all([observe("GET"), check.click()]);
    expect(requests[before]).toEqual(["GET", session]);
    return response;
  }

  try {
    const seed = await page.request.get(csrf);
    expect(seed.status()).toBe(200);
    const created = await page.request.post(url("api/member"), {
      headers: { "x-csrf-token": (await seed.json()).token },
      data: { email, password, active: true, viewer: false },
    });
    expect(created.status()).toBe(201);
    await page.goto(url("#/task"));
    await expect(submit).toBeVisible();
    page.on("pageerror", error => errors.push(error.message));
    page.on("request", r => {
      if (r.url().startsWith(url("api/"))) requests.push([r.method(), r.url()]);
    });

    await page.route(csrf, route => route.abort("failed"), { times: 1 });
    await signIn(password);
    await expect(alert).toContainText("No sign-in request was sent");
    await expect(check).toHaveCount(0);
    expect(requests).toEqual([["GET", csrf]]);

    const [denied] = await Promise.all([observe("POST"), signIn("incorrect-password")]);
    expect(denied.status()).toBe(401);
    await expect(alert).toHaveText("invalid sign-in");
    await expect(check).toHaveCount(0);
    expect(writes()).toEqual([["POST", session]]);

    // Dispatch to the browser network stack but never deliver it to the server.
    await page.route(session, route => route.abort("failed"), { times: 1 });
    const first = requests.length;
    await signIn(password);
    expect((await uncertain(first)).status()).toBe(401);
    await expect(submit).toBeVisible();
    await expect(login).toHaveValue("");
    await expect(secret).toHaveValue("");
    expect(writes()).toEqual([["POST", session], ["POST", session]]);

    // Let Chromium install the server's real cookie, then lose the body.
    await page.evaluate(session => {
      const original = window.fetch;
      window.fetch = async (...args) => {
        const response = await original(...args);
        if (response.url === session && args[1]?.method === "POST") {
          window.fetch = original;
          response.text = async () => { throw new TypeError("interrupted sign-in body"); };
        }
        return response;
      };
    }, session);
    const second = requests.length;
    const [accepted] = await Promise.all([observe("POST"), signIn(password)]);
    expect(accepted.status()).toBe(200);
    expect((await page.context().cookies(session)).some(c => c.name === "sid" && c.httpOnly)).toBe(true);
    const current = await uncertain(second);
    expect(current.status()).toBe(200);
    expect((await current.json()).email).toBe(email);
    await expect(page.locator("#who")).toContainText(email);
    await expect(page.getByRole("button", { name: "Sign out", exact: true })).toBeVisible();
    await expect(check).toHaveCount(0);
    expect(writes()).toEqual([["POST", session], ["POST", session], ["POST", session]]);
    expect(errors).toEqual([]);
  } finally { await stop(fixture); }
});
