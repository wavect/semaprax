import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

const root = process.env.SEMAPRAX_WORKBOARD_ROOT;
const email = "owner@example.test", password = "workboard-passphrase";
const title = "Private sibling task";

async function post(client, url, path, data) {
  const seed = await client.get(url("api/session/csrf"));
  expect(seed.status()).toBe(200);
  const response = await client.post(url("api/" + path), {
    data, headers: { "x-csrf-token": (await seed.json()).token },
  });
  expect(response.status()).toBe(path === "session" ? 200 : 201);
}

async function setup(page, url) {
  await post(page.request, url, "member", { email, password, active: true, viewer: false });
  await post(page.request, url, "session", { login: email, password });
  await post(page.request, url, "task", { title, points: 3, stage: "Open", review: "Open" });
  const sibling = await page.context().newPage();
  await sibling.goto(url("#/task/1"));
  await expect(sibling.locator(".view-title")).toHaveText(title);
  await page.goto(url("#/~sessions"));
  await expect(page.getByRole("heading", { name: "Active sessions" })).toBeVisible();
  return sibling;
}

for (const action of ["end all", "password change"]) {
  test("shared-session sibling clears private view after " + action, async ({ page }) => {
    test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
    const fixture = await start(root, undefined, { selfServicePassword: true });
    const url = path => new URL(path, fixture.baseURL).href;
    try {
      const sibling = await setup(page, url);
      if (action === "end all") {
        const done = page.waitForResponse(r => r.url() === url("api/session/all") && r.request().method() === "DELETE");
        await page.getByRole("button", { name: "End all sessions", exact: true }).click();
        expect((await done).status()).toBe(204);
      } else {
        await page.getByLabel("Current password", { exact: true }).fill(password);
        await page.getByLabel("New password", { exact: true }).fill("replacement-passphrase");
        await page.getByLabel("Confirm new password", { exact: true }).fill("replacement-passphrase");
        const done = page.waitForResponse(r => r.url() === url("api/session/password") && r.request().method() === "POST");
        await page.getByRole("button", { name: "Change password", exact: true }).click();
        expect((await done).status()).toBe(204);
      }
      await expect(sibling.locator(".view-title")).toHaveCount(0);
      await expect(sibling.locator("#main")).not.toContainText(title);
      const check = sibling.getByRole("button", { name: "Check session", exact: true });
      await expect(check).toBeVisible();
      const verified = sibling.waitForResponse(r => r.url() === url("api/session") && r.request().method() === "GET");
      await check.click();
      expect((await verified).status()).toBe(401);
      await expect(sibling.getByRole("heading", { name: /Sign in to/ })).toBeVisible();
    } finally { await stop(fixture); }
  });
}

test("ending other sessions preserves sibling tabs of the current session", async ({ page, browser }) => {
  test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
  const fixture = await start(root);
  const other = await browser.newContext();
  const url = path => new URL(path, fixture.baseURL).href;
  try {
    const sibling = await setup(page, url);
    await post(other.request, url, "session", { login: email, password });
    const done = page.waitForResponse(r => r.url() === url("api/session/others") && r.request().method() === "DELETE");
    page.once("dialog", dialog => dialog.accept());
    await page.getByRole("button", { name: "End other sessions", exact: true }).click();
    expect((await done).status()).toBe(204);
    await expect(page.getByText("Active sessions: 1", { exact: true })).toBeVisible();
    expect((await other.request.get(url("api/session"))).status()).toBe(401);
    await expect(sibling.locator(".view-title")).toHaveText(title);
    await expect(sibling.getByRole("button", { name: "Check session", exact: true })).toHaveCount(0);
    await sibling.reload();
    await expect(sibling.locator(".view-title")).toHaveText(title);
  } finally { await other.close(); await stop(fixture); }
});

// Let account creation and sign-in finish normally. On restart, inject
// a fault after the real snapshot rename, before the first mirror update.
const fault = new URL("./recovery-fault.mjs", import.meta.url);
const preload = new URL("data:text/javascript," + encodeURIComponent(`
  import { existsSync } from "node:fs";
  import { join } from "node:path";
  const data = process.argv[process.argv.indexOf("--data") + 1];
  if (existsSync(join(data, "state.json"))) await import(${JSON.stringify(fault.href)});
`));

for (const outcome of ["lost reply", "mirror failure", "offline"]) {
  test("sibling discards an uncertain logout after " + outcome, async ({ page }) => {
    test.skip(!root, "set SEMAPRAX_WORKBOARD_ROOT to the workboard.spx projection");
    let fixture = await start(root, undefined, outcome === "mirror failure" ? { restartable: true, preload } : {});
    const url = path => new URL(path, fixture.baseURL).href;
    const session = url("api/session");
    try {
      await post(page.request, url, "member", { email, password, active: true, viewer: false });
      await post(page.request, url, "session", { login: email, password });
      if (outcome === "mirror failure") fixture = await fixture.restart();
      const sibling = await page.context().newPage();
      for (const tab of [page, sibling]) {
        await tab.goto(url("#/task"));
        await expect(tab.locator("#who")).toContainText(email);
      }
      const writes = [], requests = [];
      page.on("request", r => { if (r.method() !== "GET") writes.push([r.method(), r.url()]); });
      sibling.on("request", r => requests.push([r.method(), r.url()]));
      if (outcome !== "mirror failure") {
        await page.route(session, async route => {
          expect(route.request().method()).toBe("DELETE");
          if (outcome === "lost reply") expect((await route.fetch()).status()).toBe(204);
          await route.abort("failed");
        }, { times: 1 });
      }
      const click = () => page.getByRole("button", { name: "Sign out", exact: true }).click();
      if (outcome === "mirror failure") {
        const [response] = await Promise.all([page.waitForResponse(session), click()]);
        expect(response.status()).toBe(503);
        expect((await response.json()).committed).toBeUndefined();
      } else await click();
      await expect(page.getByRole("alert")).toContainText("Sign-out not confirmed");
      await expect(sibling.getByRole("alert")).toContainText("may have changed");
      await expect(sibling.locator("#who")).toBeEmpty();
      await expect(sibling.locator("#nav")).toBeEmpty();
      expect(requests).toEqual([]);
      const [checked] = await Promise.all([
        sibling.waitForResponse(session),
        sibling.getByRole("button", { name: "Check session", exact: true }).click(),
      ]);
      expect(checked.status()).toBe(outcome === "offline" ? 200 : 401);
      if (outcome === "offline") await expect(sibling.locator("#who")).toContainText(email);
      else await expect(sibling.getByRole("heading", { name: /Sign in to/ })).toBeVisible();
      expect(requests.every(([method]) => method === "GET")).toBe(true);
      expect(writes).toEqual([["DELETE", session]]);
    } finally { await stop(fixture); }
  });
}
