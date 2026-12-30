import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

const root = process.env.SEMAPRAX_TRACKER_ROOT;

test("request tracker ignores late actions and sends exact ticket values", async ({ page }) => {
  test.skip(!root, "set SEMAPRAX_TRACKER_ROOT to the request tracker projection");
  const fixture = await start(resolve(root));
  const url = path => new URL(path, fixture.baseURL).href;
  try {
    await page.goto(url("#/request/new"));
    await expect(page.getByLabel("state", { exact: true })).toBeDisabled();
    await page.getByLabel("title", { exact: true }).fill("Search");
    await page.getByRole("button", { name: "Create", exact: true }).click();
    await expect(page).toHaveURL(url("#/request/1"));
    await page.goto(url("#/request/1/edit"));
    await expect(page.getByLabel("state", { exact: true })).toBeDisabled();
    await page.goto(url("#/request/1"));

    const read = async (phase, ticket) => {
      const response = await page.request.get(url("api/request/1"));
      expect(response.status()).toBe(200);
      const text = await response.text();
      expect(text).toContain(`"phase":"${phase}"`);
      expect(text).toMatch(new RegExp(`"ticket":${ticket}(?:,|})`));
      await expect(page.locator("main")).toContainText(phase);
    };
    const act = async (name, value) => {
      const form = page.getByRole("form", { name, exact: true });
      await form.getByLabel("Ticket", { exact: true }).fill(value);
      const pending = page.waitForRequest(req => req.method() === "POST" && req.url() === url(`api/request/1/actions/${name.toLowerCase()}`));
      await form.getByRole("button", { name, exact: true }).click();
      const request = await pending;
      expect(request.postData()).toBe(`{"input_ticket":${value}}`);
      const response = await request.response();
      expect(response.status()).toBe(200);
    };
    await read("Idle", "0");
    await act("Start", "2");
    await read("Waiting", "2");
    await act("Cancel", "1");
    await read("Waiting", "2");
    await act("Finish", "1");
    await read("Waiting", "2");
    await act("Cancel", "2");
    await read("Idle", "2");
    await act("Start", "2");
    await read("Idle", "2");
    await act("Finish", "2");
    await read("Idle", "2");
    await act("Start", "3");
    await read("Waiting", "3");
    await act("Finish", "3");
    await read("Visible", "3");
    await act("Cancel", "2");
    await read("Visible", "3");
    const max = "2305843009213693951";
    await act("Start", max);
    await read("Waiting", max);
    await act("Finish", max);
    await read("Visible", max);
  } finally { await stop(fixture); }
});

test("the server keeps locked state on create and compares PUT against the current row", async ({ request }) => {
  test.skip(!root, "set SEMAPRAX_TRACKER_ROOT to the request tracker projection");
  const fixture = await start(resolve(root));
  const api = path => new URL("api/" + path, fixture.baseURL).href;
  const write = async (path, data, status, method = "POST") => {
    const csrf = await request.get(api("session/csrf"));
    const response = await request.fetch(api(path), {
      method, data, headers: { "x-csrf-token": (await csrf.json()).token },
    });
    expect(response.status(), await response.text()).toBe(status);
    return response.json();
  };
  const proposal = state => ({ title: "Search", state });
  const locked = { field: "state", message: "must keep the locked value" };
  const history = async () => (await request.get(api("request/1/history"))).json();
  try {
    expect((await write("request", proposal(5), 400)).errors).toContainEqual(locked);
    expect((await write("request", proposal(0), 201)).id).toBe(1);
    expect((await write("request/1/actions/start", { input_ticket: 4 }, 200)).state).toBe(17);
    const before = await history();
    expect(before).toHaveLength(2);
    for (const state of [0, 5, 16, 18, 21]) {
      const result = await write("request/1", proposal(state), 400, "PUT");
      expect(result.errors).toContainEqual(locked);
    }
    await write("request/1/actions/start", { input_ticket: 0 }, 400);
    await write("request/1/actions/finish", { input_ticket: 4, state: 0 }, 400);
    expect(await history()).toEqual(before);
    expect(await write("request/1", { title: "Renamed", state: 17 }, 200, "PUT"))
      .toMatchObject({ title: "Renamed", state: 17 });
    expect((await write("request/1/actions/finish", { input_ticket: 4 }, 200)).state).toBe(18);
  } finally { await stop(fixture); }
});

test("miswired finish is refused without changing the saved request", async ({ page }) => {
  const miswired = process.env.SEMAPRAX_MISWIRED_TRACKER_ROOT;
  test.skip(!miswired, "set SEMAPRAX_MISWIRED_TRACKER_ROOT to the miswired tracker projection");
  const schema = await import(pathToFileURL(resolve(miswired, "schema.js")).href);
  const entity = schema.entities.find(e => e.path === "request");
  const apply = entity.actions.find(a => a.name === "finish").apply;
  let failure;
  try { apply({ title: "Search", state: 9n }, { input_ticket: 2n }); }
  catch (error) { failure = error; }
  expect(failure?.code).toBe("postcondition");
  const fixture = await start(resolve(miswired));
  const url = path => new URL(path, fixture.baseURL).href;
  try {
    await page.goto(url("#/request/new"));
    await page.getByLabel("title", { exact: true }).fill("Search");
    await page.getByRole("button", { name: "Create", exact: true }).click();
    await expect(page).toHaveURL(url("#/request/1"));
    const start = page.getByRole("form", { name: "Start", exact: true });
    await start.getByLabel("Ticket", { exact: true }).fill("2");
    await start.getByRole("button", { name: "Start", exact: true }).click();
    await expect(page.locator("main")).toContainText("Waiting");
    const finish = page.getByRole("form", { name: "Finish", exact: true });
    await finish.getByLabel("Ticket", { exact: true }).fill("2");
    await expect(finish.getByRole("button", { name: "Finish", exact: true })).toBeDisabled();

    await expect(finish.getByRole("status")).toHaveText("Action requirements are not met.");
    const csrf = await page.request.get(url("api/session/csrf"));
    expect(csrf.status()).toBe(200);
    const token = (await csrf.json()).token;
    const read = async path => {
      const response = await page.request.get(url(path));
      expect(response.status()).toBe(200);
      return response.text();
    };
    const row = () => read("api/request/1");
    const history = () => read("api/request/1/history");
    const beforeRow = await row(), beforeHistory = await history();
    expect(JSON.parse(beforeHistory)).toHaveLength(2);
    const beforeFile = readFileSync(join(fixture.dataDir, "state.json"));
    expect(beforeRow).toContain('"phase":"Waiting"');
    expect(beforeRow).toContain('"ticket":2');
    const refused = await page.request.post(url("api/request/1/actions/finish"), {
      headers: { "x-csrf-token": token }, data: { input_ticket: 2 },
    });
    expect(refused.status()).toBe(400);
    expect(await refused.text()).toContain("action unavailable");
    expect(await row()).toBe(beforeRow);
    expect(await history()).toBe(beforeHistory);
    expect(readFileSync(join(fixture.dataDir, "state.json"))).toEqual(beforeFile);

    const cancel = page.getByRole("form", { name: "Cancel", exact: true });
    await cancel.getByLabel("Ticket", { exact: true }).fill("2");
    await cancel.getByRole("button", { name: "Cancel", exact: true }).click();
    await expect(page.locator("main")).toContainText("Idle");
    expect(await row()).toContain('"phase":"Idle"');
  } finally { await stop(fixture); }
});
