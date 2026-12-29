import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

const root = process.env.SEMAPRAX_WORKBOARD_ROOT;
for (const lost of [false, true]) {
  const outcome = lost ? "checks a lost reply without replay" : "clears failed attempts and revokes both sessions";
  test("Workboard password change " + outcome, async ({ page, request: other }) => {
    test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
    const fixture = await start(root, undefined, { selfServicePassword: true });
    const url = path => new URL(path, fixture.baseURL).href;
    const session = url("api/session"), change = session + "/password", pin = "x-semaprax-session";
    const email = "owner@example.test", password = "workboard-passphrase", next = "replacement-passphrase";
    const post = async (client, path, data, status) => {
      const csrf = await client.get(session + "/csrf");
      expect(csrf.status()).toBe(200);
      const response = await client.post(path, { data, headers: { "x-csrf-token": (await csrf.json()).token } });
      expect(response.status()).toBe(status);
    };
    const fields = ["Current password", "New password", "Confirm new password"]
      .map(name => page.getByLabel(name, { exact: true }));
    const submit = page.getByRole("button", { name: "Change password", exact: true });
    const fill = async (current, confirm = next) => {
      await fields[0].fill(current);
      await fields[1].fill(next);
      await fields[2].fill(confirm);
      await submit.click();
    };
    const writes = [];
    try {
      await post(page.request, url("api/member"), { email, password, active: true, viewer: false }, 201);
      for (const client of [page.request, other]) await post(client, session, { login: email, password }, 200);
      const currentPin = (await page.request.get(session)).headers()[pin];
      expect(currentPin).toMatch(/^[a-f0-9]{64}$/);
      await page.goto(url("#/~sessions"));
      await expect(page.getByText("Active sessions: 2", { exact: true })).toBeVisible();
      page.on("request", r => { if (r.method() !== "GET") writes.push(r); });

      if (!lost) {
        await fill(password, "different-confirmation");
        await expect(page.getByRole("alert")).toContainText("do not match");
        for (const field of fields) await expect(field).toHaveValue("");
        expect(writes).toHaveLength(0);
        const [refused] = await Promise.all([page.waitForResponse(change), fill("incorrect-passphrase")]);
        expect(refused.status()).toBe(403);
        await expect(page.getByRole("alert")).toContainText("Current password is incorrect");
        for (const field of fields) await expect(field).toHaveValue("");
        expect(writes.map(r => [r.method(), r.url()])).toEqual([["POST", change]]);
        writes.length = 0;
      }

      if (lost) {
        await page.route(change, async route => {
          expect((await route.fetch()).status()).toBe(204);
          await route.abort("failed");
        }, { times: 1 });
        await fill(password);
        await expect(page.getByRole("alert")).toContainText("Password change not confirmed");
        await expect(submit).toHaveCount(0);
        const check = page.getByRole("button", { name: "Check session", exact: true });
        const [checked] = await Promise.all([page.waitForResponse(session), check.click()]);
        expect(checked.request().method()).toBe("GET");
        expect(checked.status()).toBe(401);
      } else {
        const [changed] = await Promise.all([page.waitForResponse(change), fill(password)]);
        expect(changed.status()).toBe(204);
      }
      await expect(page.getByRole("heading", { name: /Sign in to/ })).toBeVisible();
      expect(writes.map(r => [r.method(), r.url()])).toEqual([["POST", change]]);
      expect(writes[0].postDataJSON()).toEqual({ current_password: password, new_password: next });
      expect(writes[0].headers()[pin]).toBe(currentPin);
      expect(writes[0].headers()["x-csrf-token"]).toBeTruthy();
      for (const client of [page.request, other]) expect((await client.get(session)).status()).toBe(401);
      if (lost) await post(page.request, session, { login: email, password }, 401);
      await post(page.request, session, { login: email, password: next }, 200);
    } finally { await stop(fixture); }
  });
}
