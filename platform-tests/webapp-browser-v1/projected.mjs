// node projected.mjs RESTRICTED_ROOT OPEN_ROOT (Node.js 22+ and Playwright)
// RESTRICTED_ROOT is generated from projected.spx. OPEN_ROOT is the same
// source with access "signed-in" on the GET route. The open site seeds the
// private rows and is the regression for an unrestricted application.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { chromium } from "@playwright/test";
import { start, stop } from "./tests/fixture.mjs";

assert.equal(process.argv.length, 4, "usage: node projected.mjs RESTRICTED_ROOT OPEN_ROOT");
const restrictedRoot = resolve(process.argv[2]), openRoot = resolve(process.argv[3]);
const password = "projected-local-password";
const agent = "agent@example.test", viewer = "viewer@example.test";
const NOTE = "PRIVATE-NOTE-4f1c", STAFF_NOTE = "PRIVATE-NOTE-9b2e", HELPER = "PRIVATE-HELPER-7Q4";
const STAFF_TITLE = "Staff incident";
// Stored values, stored names and the private helper must all stay on the server.
const PRIVATE = [NOTE, STAFF_NOTE, HELPER, "internal_notes", "customer_ref", "severity_score", "staff_only", "match_vip_code"];
const first = { subject: "Printer offline", status: "Open", internal_notes: NOTE, customer_ref: HELPER, severity_score: 3, staff_only: false };
const second = { subject: STAFF_TITLE, status: "Open", internal_notes: STAFF_NOTE, customer_ref: "plain", severity_score: 9, staff_only: true };
// highlight deliberately discloses whether the customer code matched.
const row1 = { id: 1, title: "Printer offline", badge: "Open", highlight: true };
const row2 = { id: 2, title: STAFF_TITLE, badge: "Open", highlight: false };

let fixture, browser, restricted = false;
function clean(text, where, denied = []) {
  for (const word of [...PRIVATE, ...denied]) assert.ok(!text.includes(word), `${where} disclosed ${word}`);
}

// This client is independent of the browser cookie jar. Every response of
// the restricted site is checked, including refusals and headers.
async function request(method, path, statuses, { cookie = "", body, headers = {}, csrf = true, denied } = {}) {
  const all = { cookie, ...headers };
  if (method !== "GET" && csrf) {
    const seed = await request("GET", "api/session/csrf", 200, { cookie });
    all.cookie = [cookie, seed.cookie].filter(Boolean).join("; ");
    all["x-csrf-token"] = seed.data.token;
  }
  if (body !== undefined) all["content-type"] = "application/json";
  const res = await fetch(new URL(path, fixture.baseURL), {
    method, headers: all, body: body === undefined ? undefined : JSON.stringify(body),
    redirect: "error", signal: AbortSignal.timeout(10000),
  });
  const text = await res.text();
  assert.ok([statuses].flat().includes(res.status), `${method} ${path}: ${res.status} ${text}`);
  if (restricted) clean(JSON.stringify([...res.headers]) + text, `${method} ${path}`, denied);
  const json = res.headers.get("content-type")?.includes("json");
  return { status: res.status, headers: res.headers, text, data: json && text ? JSON.parse(text) : null,
    cookie: res.headers.get("set-cookie")?.split(";")[0] };
}
const login = async (email) => (await request("POST", "api/session", 200, { body: { login: email, password } })).cookie;
const snapshot = () => ["state.json", "audit.jsonl"].map((name) => readFileSync(join(fixture.dataDir, name)));
async function unchanged(what, work) {
  const before = snapshot();
  const result = await work();
  snapshot().forEach((bytes, i) => assert.ok(bytes.equals(before[i]), `${what} changed stored state`));
  return result;
}
const refuse = (method, path, statuses, options) =>
  unchanged(`${method} ${path}`, () => request(method, path, statuses, options));
async function pins() {
  const { text } = await request("GET", "schema.js", 200);
  const pin = (name) => {
    const match = new RegExp(`export const ${name} = "(sha256:[0-9a-f]{64})"`).exec(text);
    assert.ok(match, "missing " + name);
    return match[1];
  };
  return { "x-semaprax-source": pin("sourceDigest"), "x-semaprax-projection": pin("projectionDigest") };
}

// Record every response the page receives, so an unexpected request counts too.
const pages = [];
function watch(page, denied = []) {
  const seen = { page, denied, bodies: new Map(), pending: [] };
  const check = async (res) => {
    const path = new URL(res.url()).pathname, headers = JSON.stringify(res.headers());
    const text = await res.text().catch(() => ""); // 204 and replaced documents
    if (text) seen.bodies.set(`${res.request().method()} ${path}`, text);
    clean(headers + text, "browser response " + path, denied);
  };
  page.on("response", (res) => {
    const checked = check(res);
    checked.catch(() => {}); // settle() reports it, not an unhandled rejection
    seen.pending.push(checked);
  });
  pages.push(seen);
  return seen;
}
async function settle(seen, ...required) {
  await Promise.all(seen.pending);
  for (const key of required) assert.ok(seen.bodies.get(key), "browser response not checked: " + key);
  clean(await seen.page.content(), "rendered page", seen.denied);
}
async function open(email) {
  const page = await (await browser.newContext({ acceptDownloads: true })).newPage();
  const seen = restricted ? watch(page, email === viewer ? [STAFF_TITLE] : []) : null;
  await page.goto(fixture.baseURL);
  await page.getByLabel("email", { exact: true }).fill(email);
  await page.getByLabel("password", { exact: true }).fill(password);
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await page.getByRole("button", { name: "Sign out", exact: true }).waitFor();
  return { page, seen };
}
const go = (page, hash) => page.evaluate((next) => { location.hash = next; }, hash);
const button = (page, name) => page.getByRole("button", { name, exact: true });
async function absent(page, ...locators) {
  for (const locator of locators) assert.equal(await locator.count(), 0, `unexpected control: ${locator}`);
}

try {
  // ---- unrestricted application: unchanged behavior, and the seed ----
  fixture = await start(openRoot, undefined, { restartable: true });
  browser = await chromium.launch({ headless: true });
  await request("POST", "api/member", 201, { body: { email: agent, password, active: true, agent: true } });
  let staff = await login(agent);
  await request("POST", "api/member", 201, { cookie: staff, body: { email: viewer, password, active: true, agent: false } });
  await request("POST", "api/ticket", 201, { cookie: staff, body: { ...first, subject: "Draft" } });
  await request("PUT", "api/ticket/1", 200, { cookie: staff, body: first });
  await request("POST", "api/ticket", 201, { cookie: staff, body: second });
  assert.deepEqual((await request("GET", "api/ticket/1", 200, { cookie: staff })).data, { id: 1, ...first });
  assert.equal((await request("GET", "api/ticket/1/history", 200, { cookie: staff })).data.length, 2);
  // The sentinel is now in storage and in the audit log that outlives the policy change.
  assert.ok((await request("GET", "api/audit", 200, { cookie: staff })).text.includes(NOTE));
  const openPins = await pins();
  const { page: stale } = await open(agent);
  await go(stale, "#/ticket/1");
  await stale.getByText(NOTE).first().waitFor();
  await stale.getByRole("heading", { name: "History", exact: true }).waitFor();
  await stale.getByRole("link", { name: "Edit", exact: true }).waitFor();

  // ---- policy change over the same rows, origin and browser ----
  fixture = await fixture.restart(restrictedRoot);
  restricted = true;
  const projectedPins = await pins();
  assert.notEqual(projectedPins["x-semaprax-projection"], openPins["x-semaprax-projection"]);
  const staleSeen = watch(stale);
  await go(stale, "#/ticket");
  await stale.getByText("Application changed. Reload this page.").waitFor();
  await settle(staleSeen);
  await button(stale, "Reload page").click();
  await stale.locator("#who button, .signin").first().waitFor();
  await settle(staleSeen, "GET /schema.js");

  staff = await login(agent);
  const reader = await login(viewer);
  const asStaff = { cookie: staff }, asReader = { cookie: reader, denied: [STAFF_TITLE] };
  await refuse("GET", "api/ticket/1", 412, { ...asStaff, headers: openPins });
  await refuse("POST", "tickets/1/resolve", 412, { ...asStaff, headers: openPins, body: {} });
  await request("GET", "api/ticket/1", 200, { ...asStaff, headers: projectedPins });

  // Every generated file by name, whether or not the server publishes it.
  const served = [];
  for (const entry of readdirSync(restrictedRoot, { withFileTypes: true })) {
    if (!entry.isFile()) continue;
    if ((await request("GET", encodeURIComponent(entry.name), [200, 404])).status === 200) served.push(entry.name);
  }
  assert.deepEqual(served.sort(), ["app.js", "index.html", "runtime.js", "schema.js", "style.css"]);

  // ---- independent HTTP client: one projection on every read ----
  for (const [who, rows] of [[asStaff, [row1, row2]], [asReader, [row1]]]) {
    const read = async (path) => (await request("GET", path, 200, who)).data;
    assert.deepEqual(await read("tickets/1"), { title: row1.title, badge: row1.badge, highlight: row1.highlight });
    assert.deepEqual(await read("api/ticket/1"), row1);
    assert.deepEqual(await read("api/ticket"), rows);
    assert.deepEqual(await read("api/ticket/page?limit=10"), { rows, next_after: null });
    assert.deepEqual(await read("api/ticket/window?page=1"), { page: 1, total: rows.length, rows });
    assert.deepEqual(await read("api/ticket/window?page=1&sort=title&dir=asc"), { page: 1, total: rows.length, rows });
    assert.deepEqual(await read("api/ticket?filter.highlight=true"), [row1]);
    assert.deepEqual(await read("api/ticket?q=printer"), [row1]);
    // Search sees published text only. A hit would confirm a private value.
    for (const secret of [NOTE, STAFF_NOTE, HELPER]) {
      const q = encodeURIComponent(secret);
      assert.deepEqual(await read("api/ticket?q=" + q), []);
      assert.deepEqual(await read("api/ticket/page?limit=10&q=" + q), { rows: [], next_after: null });
      assert.deepEqual(await read("api/ticket/window?page=1&q=" + q), { page: 1, total: 0, rows: [] });
    }
    assert.deepEqual(await read("api/~labels?entity=ticket"),
      [{ entity: "ticket", labels: rows.map(({ id, title }) => ({ id, label: title })) }]);
    assert.deepEqual((await read("api/~dashboard")).ticket, { count: String(rows.length), enums: {} });
    assert.equal((await request("GET", "api/ticket?format=csv", 200, who)).text,
      ["id,title,badge,highlight", ...rows.map((r) => Object.values(r).join(","))].join("\r\n") + "\r\n");
    for (const path of ["api/ticket/window?page=1&sort=internal_notes", "api/ticket/window?page=1&sort=severity_score",
      "api/ticket/window?page=1&filter.staff_only=true", "api/ticket?filter.staff_only=true",
      "api/ticket/page?limit=10&filter.staff_only=true"]) await refuse("GET", path, 400, who);
    for (const path of ["api/ticket/1/history", "api/ticket/1/links", "api/ticket/1/links?limit=5",
      "api/ticket/1/internal_notes", "api/ticket/1/uploads/internal_notes", "api/~live"])
      await refuse("GET", path, [403, 404, 405], who);
    for (const path of ["tickets/1?fields=internal_notes", "tickets/1/", "tickets/01", "tickets/%31", "Ticket/1",
      "api/ticket/99", "api/%00"]) await refuse("GET", path, 404, who);
  }
  await refuse("GET", "tickets/2", 404, asReader);
  await refuse("GET", "api/ticket/2", 404, asReader);
  for (const path of ["tickets/1", "api/ticket", "api/ticket/1", "api/ticket?format=csv", "api/ticket/window?page=1",
    "api/audit", "api/~dashboard", "api/~labels?entity=ticket"]) await refuse("GET", path, 401, { denied: [STAFF_TITLE, row1.title] });
  const facts = (await request("GET", "api/audit", 200, asStaff)).data;
  assert.ok(facts.some((fact) => fact.entity === "member"), "unrestricted audit facts remain");
  assert.ok(facts.every((fact) => fact.entity !== "ticket"), "projected audit facts are withheld");
  await refuse("GET", "api/audit", 403, asReader);

  // ---- no generic write, for any role, and no widened action ----
  const closed = [400, 403, 404, 405, 409, 428];
  for (const who of [asStaff, asReader]) {
    await refuse("POST", "api/ticket", closed, { ...who, body: first });
    await refuse("POST", "api/ticket/once", closed, { ...who, body: first });
    await refuse("GET", "api/ticket/once", closed, who);
    await refuse("PUT", "api/ticket/1", closed, { ...who, body: first });
    await refuse("PUT", "api/ticket/1", closed, { ...who, body: { title: "x", badge: "x", highlight: false } });
    await refuse("DELETE", "api/ticket/1", closed, who);
    await refuse("GET", "api/session/csrf", [400, 403, 404], { ...who, headers: { "x-semaprax-create-for": "ticket" } });
    await refuse("POST", "api/ticket/1/actions/resolve", 404, { ...who, body: {} });
    await refuse("POST", "api/ticket/1/actions/resolve/guarded", 404, { ...who, body: {} });
  }
  const levels = { input_levels: 2 };
  await refuse("POST", "tickets/1/escalate", 401, { body: levels });
  await refuse("POST", "tickets/1/escalate", 403, { ...asReader, body: levels });
  await refuse("POST", "tickets/2/escalate", 404, { ...asReader, body: levels });
  await refuse("POST", "tickets/1/escalate", 403, { ...asStaff, body: levels, csrf: false });
  for (const body of [{}, { input_levels: 0 }, { input_levels: "2" }, { input_levels: "9223372036854775807" },
    { input_levels: 2, severity_score: 99 }, { input_levels: 2, internal_notes: "x" }])
    await refuse("POST", "tickets/1/escalate", 400, { ...asStaff, body });

  // A row tag covers published values only. Otherwise it would confirm
  // guesses at private ones, or signal a change the caller may not see.
  const before = await request("GET", "api/ticket/1", 200, asStaff);
  const tag = before.headers.get("x-semaprax-row");
  assert.equal(tag, createHash("sha256").update("ticket\n" + before.text).digest("hex"));
  await refuse("POST", "tickets/1/escalate", 412, { ...asStaff, body: levels, headers: { "x-semaprax-if-row": "0".repeat(64) } });
  const escalated = await request("POST", "tickets/1/escalate", 200, { ...asStaff, body: levels, headers: { "x-semaprax-if-row": tag } });
  assert.deepEqual(escalated.data, row1);
  assert.equal((await request("GET", "api/ticket/1", 200, asStaff)).headers.get("x-semaprax-row"), tag);

  // ---- generated UI, read-only role ----
  const required = ["GET /schema.js", "GET /app.js", "GET /api/ticket/window", "GET /api/ticket/1"];
  {
    const { page, seen } = await open(viewer);
    await go(page, "#/ticket");
    await page.getByRole("link", { name: row1.title, exact: true }).waitFor();
    assert.equal(await page.locator(".view-grid li").count(), 1);
    await go(page, "#/ticket/2");
    await page.getByText("Ticket 2 not found.").waitFor();
    await go(page, "#/ticket/1");
    await button(page, "Resolve").waitFor();
    await unchanged("viewer action", async () => {
      await button(page, "Resolve").click();
      await page.getByText("This action is not permitted.").waitFor();
    });
    await settle(seen, ...required, "POST /tickets/1/resolve");
  }

  // ---- generated UI, permitted workflow ----
  {
    const { page, seen } = await open(agent);
    const schema = await page.evaluate(async () => {
      const { entities } = await import("/schema.js");
      const ticket = entities.find((e) => e.path === "ticket"), member = entities.find((e) => e.path === "member");
      return { projected: ticket.projected, fields: ticket.fields.map((f) => f.name), member: member.projected ?? null,
        actions: ticket.actions.map((a) => ({ name: a.name, keys: Object.keys(a), inputs: a.inputs ?? [] })) };
    });
    assert.equal(schema.projected, true);
    assert.equal(schema.member, null);
    assert.deepEqual(schema.fields, ["title", "badge", "highlight"]);
    assert.deepEqual(schema.actions.map((a) => a.name).sort(), ["escalate", "resolve"]);
    for (const action of schema.actions) assert.ok(action.keys.every((key) => key === "name" || key === "inputs"));
    assert.deepEqual(schema.actions.find((a) => a.name === "escalate").inputs, [{ name: "input_levels", type: "int" }]);

    await go(page, "#/member");
    await page.getByRole("link", { name: "+ New Member", exact: true }).waitFor(); // other entities keep their forms
    await go(page, "#/ticket");
    await page.getByRole("link", { name: STAFF_TITLE, exact: true }).waitFor();
    assert.equal(await page.locator(".view-grid li").count(), 2);
    await button(page, "List").click();
    await page.locator("tbody tr").first().waitFor();
    assert.deepEqual(await page.locator("thead th").allTextContents(), ["id", "title", "badge", "highlight", "Actions"]);
    await absent(page, page.getByRole("link", { name: "+ New Ticket" }), page.getByRole("link", { name: "edit", exact: true }),
      button(page, "delete"));
    const [download] = await Promise.all([page.waitForEvent("download"),
      page.getByRole("link", { name: "Export CSV", exact: true }).click()]);
    const csv = readFileSync(await download.path(), "utf8");
    clean(csv, "exported CSV");
    assert.equal(csv.split("\r\n")[0], "id,title,badge,highlight");
    await page.getByLabel("search", { exact: true }).fill(NOTE);
    await page.getByText("Page 1 of 1 · 0 rows").waitFor();
    await page.getByLabel("search", { exact: true }).fill("");
    await page.getByText("Page 1 of 1 · 2 rows").waitFor();

    for (const hash of ["#/ticket/1/edit", "#/ticket/new"]) {
      await go(page, hash);
      await page.getByText("Page not found.").waitFor();
      await absent(page, page.locator("#main form"));
      await go(page, "#/ticket");
      await page.locator(".pager").waitFor();
    }
    await go(page, "#/ticket/1");
    await button(page, "Resolve").waitFor();
    assert.deepEqual(await page.locator("dl dt").allTextContents(), ["id", "title", "badge", "highlight"]);
    await absent(page, page.getByRole("link", { name: "Edit", exact: true }), button(page, "Delete"),
      page.getByRole("heading", { name: "History", exact: true }));

    await unchanged("rejected browser action", async () => {
      await page.getByLabel("Levels", { exact: true }).fill("0");
      await button(page, "Escalate").click();
      await page.getByText("Action unavailable.").waitFor();
    });
    await page.getByLabel("Levels", { exact: true }).fill("2");
    await button(page, "Escalate").click();
    await page.getByText("Escalate completed for Ticket #1.").waitFor();
    // The browser derives the guard from the published row alone.
    await page.getByLabel("Require unchanged row", { exact: true }).check();
    await button(page, "Resolve").click();
    await page.getByText("Resolve completed for Ticket #1.").waitFor();
    assert.equal(await page.locator(".view-badge").textContent(), "Resolved");
    await unchanged("repeated browser action", async () => {
      await button(page, "Resolve").click();
      await page.getByText("Action unavailable.").waitFor();
    });
    await settle(seen, ...required, "POST /tickets/1/escalate", "POST /tickets/1/resolve");
  }
  await refuse("POST", "tickets/1/escalate", 412, { ...asStaff, body: levels, headers: { "x-semaprax-if-row": tag } });
  assert.deepEqual((await request("GET", "api/ticket/1", 200, asReader)).data, { ...row1, badge: "Resolved" });
  for (const seen of pages) await settle(seen);
  await browser.close();
  browser = null;

  // ---- reverting the policy shows the exact stored result ----
  fixture = await fixture.restart(openRoot);
  restricted = false;
  staff = await login(agent);
  await refuse("GET", "api/ticket/1", 412, { cookie: staff, headers: projectedPins });
  assert.deepEqual((await request("GET", "api/ticket/1", 200, { cookie: staff })).data,
    { id: 1, ...first, status: "Resolved", severity_score: 7 });
  assert.deepEqual((await request("GET", "api/ticket/2", 200, { cookie: staff })).data, { id: 2, ...second });
  console.log("Projected tickets: two roles, every read surface, refused writes, permitted actions, stale clients and the unrestricted app passed");
} finally {
  if (browser) await browser.close();
  await stop(fixture);
}
