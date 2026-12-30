import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

const root = process.env.SEMAPRAX_WORKBOARD_ROOT;
for (const [reply, outcome] of [
  ["ok", "returns to sign-in"],
  ["lost", "checks a lost reply without replay"],
  ["committed", "reports a committed mirror failure without replay"],
]) {
  test("Workboard ends both browser sessions and " + outcome, async ({ page, browser }) => {
    test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
    const fixture = await start(root);
    const url = path => new URL(path, fixture.baseURL).href;
    const session = url("api/session"), all = session + "/all", pin = "x-semaprax-session";
    const sessions = page.getByRole("link", { name: "Sessions", exact: true });
    const signIn = page.getByRole("heading", { name: /Sign in to/ });
    const credentials = async tab => {
      await tab.getByLabel("email").fill("owner@example.test");
      await tab.getByLabel("password").fill("workboard-passphrase");
    };
    const login = async tab => {
      await credentials(tab);
      await tab.getByRole("button", { name: "Sign in", exact: true }).click();
      await expect(tab.getByRole("button", { name: "Sign out", exact: true })).toBeVisible();
    };
    const other = await browser.newContext();
    try {
      await page.goto(url("#/member/new"));
      await credentials(page);
      await expect(sessions).toHaveCount(0);
      await page.getByLabel("active").check();
      await page.getByRole("button", { name: "Create" }).click();
      await expect(signIn).toBeVisible();
      await expect(sessions).toHaveCount(0);
      await login(page);
      const second = await other.newPage();
      await second.goto(url("#/task"));
      await login(second);
      const current = await page.request.get(session);
      const secondSession = await other.request.get(session);
      expect(current.status()).toBe(200);
      expect(secondSession.status()).toBe(200);
      const currentPin = current.headers()[pin];
      expect(currentPin).toMatch(/^[a-f0-9]{64}$/);
      expect(secondSession.headers()[pin]).not.toBe(currentPin);

      const [summary] = await Promise.all([page.waitForResponse(all), sessions.click()]);
      expect(summary.request().method()).toBe("GET");
      expect(summary.status()).toBe(200);
      expect(await summary.json()).toEqual({ active: 2, issuedAt: expect.any(Number), expiresAt: expect.any(Number) });
      await expect(page).toHaveURL(url("#/~sessions"));
      await expect(page.getByRole("heading", { name: "Active sessions", exact: true })).toBeVisible();
      await expect(page.getByText("Active sessions: 2", { exact: true })).toBeVisible();

      await expect(page.locator("time")).toHaveCount(2);

      const writes = [];
      page.on("request", request => {
        if (request.method() !== "GET") writes.push(request);
      });
      const end = page.getByRole("button", { name: "End all sessions", exact: true });
      if (reply !== "ok") {
        await page.route(all, async route => {
          expect((await route.fetch()).status()).toBe(204);
          if (reply === "lost") return route.abort("failed");
          await route.fulfill({
            status: 503,
            json: { error: "mutation committed; persistence mirror recovery required", committed: true },
          });
        }, { times: 1 });
        await end.click();
        await expect(page.getByRole("alert")).toContainText(reply === "lost"
          ? "Ending all sessions not confirmed. You may still be signed in."
          : "All sessions ended. The change was committed. Ask the operator to restart the server to repair persistence mirrors.");
        const check = page.getByRole("button", { name: "Check session", exact: true });
        await expect(check).toBeVisible();
        await expect(end).toHaveCount(0);
        const [checked] = await Promise.all([page.waitForResponse(session), check.click()]);
        expect(checked.request().method()).toBe("GET");
        expect(checked.status()).toBe(401);
      } else {
        const [ended] = await Promise.all([page.waitForResponse(all), end.click()]);
        expect(ended.status()).toBe(204);
      }
      await expect(signIn).toBeVisible();
      await expect(sessions).toHaveCount(0);
      expect(writes.map(r => [r.method(), r.url()])).toEqual([["DELETE", all]]);
      expect(writes[0].headers()[pin]).toBe(currentPin);
      expect(writes[0].headers()["x-csrf-token"]).toBeTruthy();
      expect((await page.request.get(session)).status()).toBe(401);
      expect((await other.request.get(session)).status()).toBe(401);
    } finally {
      await other.close();
      await stop(fixture);
    }
  });
}

for (const reply of ["ok", "lost", "committed"]) {
  test("Workboard ends other sessions: " + reply, async ({ page, browser }) => {
    test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
    const fixture = await start(root);
    const url = path => new URL(path, fixture.baseURL).href;
    const session = url("api/session"), others = session + "/others";
    const secondContext = await browser.newContext();
    const login = async tab => {
      await tab.getByLabel("email").fill("owner@example.test");
      await tab.getByLabel("password").fill("workboard-passphrase");
      await tab.getByRole("button", { name: "Sign in", exact: true }).click();
      await expect(tab.getByRole("button", { name: "Sign out", exact: true })).toBeVisible();
    };
    try {
      await page.goto(url("#/member/new"));
      await page.getByLabel("email").fill("owner@example.test");
      await page.getByLabel("password").fill("workboard-passphrase");
      await page.getByLabel("active").check();
      await page.getByRole("button", { name: "Create" }).click();
      await login(page);
      const second = await secondContext.newPage();
      await second.goto(url("#/task"));
      await login(second);
      const current = await page.request.get(session);
      const pin = current.headers()["x-semaprax-session"];
      expect(pin).toMatch(/^[a-f0-9]{64}$/);
      await page.getByRole("link", { name: "Sessions", exact: true }).click();
      await expect(page.getByText("Active sessions: 2", { exact: true })).toBeVisible();
      const writes = [];
      page.on("request", request => { if (request.method() !== "GET") writes.push(request); });
      const end = page.getByRole("button", { name: "End other sessions", exact: true });
      page.once("dialog", dialog => dialog.accept());
      if (reply !== "ok") {
        await page.route(others, async route => {
          expect((await route.fetch()).status()).toBe(204);
          if (reply === "lost") return route.abort("failed");
          await route.fulfill({ status: 503, json: { committed: true } });
        }, { times: 1 });
        await end.click();
        await expect(page.getByRole("alert")).toContainText(reply === "lost"
          ? "Ending other sessions not confirmed."
          : "Other sessions ended. The change was committed. Ask the operator to restart the server to repair persistence mirrors.");
        await page.getByRole("button", { name: "Check session", exact: true }).click();
      } else {
        const [ended] = await Promise.all([page.waitForResponse(others), end.click()]);
        expect(ended.status()).toBe(204);
      }
      await expect(page.getByText("Active sessions: 1", { exact: true })).toBeVisible();
      expect(writes.map(r => [r.method(), r.url()])).toEqual([["DELETE", others]]);
      expect(writes[0].headers()["x-semaprax-session"]).toBe(pin);
      expect(writes[0].headers()["x-csrf-token"]).toBeTruthy();
      expect(writes[0].postData()).toBeNull();
      expect((await page.request.get(session)).status()).toBe(200);
      expect((await secondContext.request.get(session)).status()).toBe(401);
    } finally {
      await secondContext.close();
      await stop(fixture);
    }
  });
}
