import { request } from "node:http";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { expect, test } from "@playwright/test";
import { start, stop } from "./fixture.mjs";

const root = process.env.SEMAPRAX_WORKBOARD_ROOT;
const retitled = process.env.SEMAPRAX_RETITLED_WORKBOARD_ROOT;
const previous = process.env.SEMAPRAX_OLD_WORKBOARD_ROOT;
const projection = "x-semaprax-projection";
const source = "x-semaprax-source", mismatch = "x-semaprax-source-mismatch";
const message = "Application changed. Reload this page.";

async function refused(response) {
  expect(response.status()).toBe(412);
  expect(response.headers()[mismatch]).toBe("1");
  expect(await response.json()).toEqual({ error: message });
}

// Node sends the array as two actual header lines. Each digest alone is
// correct, so a first- or last-value implementation would run the action.
function duplicate(target, headers, pin, digest) {
  return new Promise((ok, fail) => {
    const req = request(target, { method: "POST", headers: {
      ...headers, [pin]: [digest, digest], "content-type": "application/json",
    } }, (res) => {
      let text = "";
      res.setEncoding("utf8");
      res.on("data", (chunk) => { text += chunk; });
      res.on("error", fail);
      res.on("end", () => ok([res.statusCode, res.headers[mismatch], text]));
    });
    req.on("error", fail);
    req.setTimeout(5000, () => req.destroy(new Error("duplicate pin request timed out")));
    req.end("{}");
  });
}

test("bind Workboard reads, writes and CSV to the loaded source until explicit reload", async ({ page }) => {
  test.skip(!root || !previous, "set SEMAPRAX_WORKBOARD_ROOT and SEMAPRAX_OLD_WORKBOARD_ROOT to two Workboard projections");
  await exercise(page, previous, source);
});

test("bind Workboard reads, writes and CSV to a projection of identical source until explicit reload", async ({ page }) => {
  test.skip(!root || !retitled, "set SEMAPRAX_WORKBOARD_ROOT and SEMAPRAX_RETITLED_WORKBOARD_ROOT");
  await exercise(page, retitled, projection);
});

async function exercise(page, staleRoot, pin) {
  const schema = (dir) => import(pathToFileURL(resolve(dir, "schema.js")).href);
  const live = await schema(root), staleSchema = await schema(staleRoot);
  const field = pin === source ? "sourceDigest" : "projectionDigest";
  const current = live[field], old = staleSchema[field];
  const matchingSource = pin === projection ? { [source]: live.sourceDigest } : {};
  if (pin === projection) {
    expect(staleSchema.sourceDigest).toBe(live.sourceDigest);
    expect(staleSchema.app.title).not.toBe(live.app.title);
  }
  for (const digest of [current, old]) expect(digest).toMatch(/^sha256:[0-9a-f]{64}$/);
  expect(old).not.toBe(current);

  const fixture = await start(resolve(root));
  const url = (path) => new URL(path, fixture.baseURL).href;
  const endpoint = (path) => url("api/" + path);
  const session = endpoint("session"), row = endpoint("task/1"), action = row + "/actions/add_point";
  const csrf = async () => {
    const response = await page.request.get(session + "/csrf");
    expect(response.status()).toBe(200);
    return { "x-csrf-token": (await response.json()).token };
  };
  const write = async (target, data, digest, method = "POST") => page.request.fetch(target, {
    method, data, headers: { ...await csrf(), ...matchingSource, ...(digest === undefined ? {} : { [pin]: digest }) },
  });
  const read = async (target) => {
    const response = await page.request.get(target);
    expect(response.status()).toBe(200);
    return response.text();
  };
  const stored = async () => [await read(row), await read(row + "/history"), await read(session)];
  try {
    const email = "owner@example.test", password = "workboard-passphrase";
    expect((await write(endpoint("member"), { email, password, viewer: false, active: true })).status()).toBe(201);
    const credentials = { login: email, password };
    await refused(await write(session, credentials, old));
    expect((await page.request.get(session)).status()).toBe(401);
    expect((await write(session, credentials)).status()).toBe(200);
    expect((await write(endpoint("task"), { title: "Shared", points: 2, stage: "Open", review: "Open" })).status()).toBe(201);

    const before = await stored();
    const staleHeaders = { ...matchingSource, [pin]: old };
    for (const target of [session, session + "/csrf", row, endpoint("task?format=csv")]) {
      const response = await page.request.get(target, { headers: staleHeaders });
      await refused(response);
      expect(response.headers()["set-cookie"]).toBeUndefined();
    }
    // A missing CSRF token would ordinarily reject this write with 403.
    await refused(await page.request.post(action, { headers: staleHeaders, data: {} }));
    await refused(await write(session, undefined, old, "DELETE"));
    expect(await stored()).toEqual(before);
    for (const digest of [old, "invalid", current.slice(0, -1), current.toUpperCase()]) {
      await refused(await write(action, {}, digest));
      expect(await stored()).toEqual(before);
    }
    const headers = await csrf();
    const cookie = (await page.context().cookies(action)).map((c) => c.name + "=" + c.value).join("; ");
    const [status, marker, text] = await duplicate(action, { ...headers, ...matchingSource, cookie }, pin, current);
    expect([status, marker, JSON.parse(text)]).toEqual([412, "1", { error: message }]);
    expect(await stored()).toEqual(before);
    // Legacy clients can still omit the optional header.
    expect((await write(action, {})).status()).toBe(200);
    const latest = await stored();
    expect(JSON.parse(latest[0]).points).toBe(3);

    const requests = [];
    const livePins = [live.sourceDigest, live.projectionDigest];
    for (const digest of livePins) expect(digest).toMatch(/^sha256:[0-9a-f]{64}$/);
    page.on("request", (req) => {
      if (req.url().startsWith(url("api/")))
        requests.push([req.method(), req.url(), req.headers()[source], req.headers()[projection]]);
    });
    await page.route(url("schema.js"), (route) => route.fulfill({
      path: resolve(staleRoot, "schema.js"), contentType: "text/javascript",
    }), { times: 1 });
    const stale = page.waitForResponse(session);
    await page.goto(url("#/task/1"));
    await refused(await stale);
    await expect(page.getByRole("alert")).toContainText(message);
    const reload = page.getByRole("button", { name: "Reload page" });
    await expect(reload).toBeVisible();
    await expect(page.locator(".view-title, .hist")).toHaveCount(0);
    expect(requests).toEqual([["GET", session, staleSchema.sourceDigest, staleSchema.projectionDigest]]);
    expect(await stored()).toEqual(latest);

    requests.length = 0;
    await reload.click();
    await expect(page.locator(".view-subtitle")).toHaveText("Points 3");
    await expect(page.locator(".hist > li")).toHaveCount(2);
    expect(await stored()).toEqual(latest);
    await page.getByRole("button", { name: "Add point", exact: true }).click();
    await expect(page.locator(".view-subtitle")).toHaveText("Points 4");
    await expect(page.locator(".hist > li")).toHaveCount(3);
    await page.goto(url("#/task"));
    const [download] = await Promise.all([
      page.waitForEvent("download"), page.getByRole("link", { name: "Export CSV" }).click(),
    ]);
    expect(await download.failure()).toBeNull();
    expect(requests.every(([, , src, proj]) => src === live.sourceDigest && proj === live.projectionDigest)).toBe(true);
    for (const target of [session, row, endpoint("~labels?entity=member"), row + "/history",
      session + "/csrf", endpoint("task/window?page=1"), endpoint("task?format=csv")]) {
      expect(requests).toContainEqual(["GET", target, ...livePins]);
    }
    expect(requests.filter(([method]) => method !== "GET")).toEqual([["POST", action, ...livePins]]);
    const [saved, history, account] = await stored();
    expect(JSON.parse(saved).points).toBe(4);
    expect(JSON.parse(history).map((entry) => entry.action)).toEqual(["create", "update", "update"]);

    // Simulate deployment after rendering. Only the CSRF request goes to
    // the other real server. Don't forward the original session cookies.
    await page.goto(url("#/task/1"));
    await expect(page.locator(".hist > li")).toHaveCount(3);
    const changed = await start(resolve(staleRoot));
    try {
      await page.route(session + "/csrf", async (route) => {
        const response = await fetch(new URL("api/session/csrf", changed.baseURL), {
          headers: { ...matchingSource, [pin]: route.request().headers()[pin] }, redirect: "error",
        });
        expect(response.status).toBe(412);
        expect(response.headers.has("set-cookie")).toBe(false);
        await route.fulfill({ status: response.status, headers: Object.fromEntries(response.headers),
          body: await response.text() });
      }, { times: 1 });
      requests.length = 0;
      await page.getByRole("button", { name: "Add point", exact: true }).click();
      await expect(reload).toBeVisible();
      expect(requests).toEqual([["GET", session + "/csrf", ...livePins]]);
      expect(await stored()).toEqual([saved, history, account]);
      await reload.click();
      await expect(page.locator(".view-subtitle")).toHaveText("Points 4");
      await expect(page.locator(".hist > li")).toHaveCount(3);
      expect(requests.some(([method]) => method !== "GET")).toBe(false);
    } finally { await stop(changed); }
  } finally { await stop(fixture); }
}
