// Opt-in synthetic browser regression for the generated dashboard and Wasm.
//   node browser.mjs WEB_PACKAGE DASHBOARD_SITE PLAYWRIGHT_PACKAGE [CHROMIUM]
// It uses an installed Playwright, never downloads one, and stays on loopback.
// Every screen and decision under test is generated from .spx source.
import assert from "node:assert/strict";
import { assignmentScenario } from "./browser-assignments-test.mjs";
import { createHash } from "node:crypto";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { isAbsolute, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { GUARDS, password, start, succeed } from "../support-desk/client.mjs";

const values = process.argv.slice(2);
if (values.length < 3 || values.length > 4) {
  console.error("usage: node browser.mjs WEB_PACKAGE DASHBOARD_SITE PLAYWRIGHT_PACKAGE [CHROMIUM]");
  process.exit(2);
}
const [web, site, playwright, executable] = values.map(path => resolve(path));
assert.ok(process.env.TMPDIR && isAbsolute(process.env.TMPDIR) && existsSync(process.env.TMPDIR),
  "set TMPDIR to an existing private directory on the external volume");
const { chromium } = createRequire(import.meta.url)(playwright);
const { sourceDigest } = await import(pathToFileURL(join(site, "schema.js")));
const source = readFileSync(new URL("./dashboard.spx", import.meta.url));
assert.equal(sourceDigest, "sha256:" + createHash("sha256").update(source).digest("hex"), "stale dashboard site");
// Keep the checked shared domain rules aligned with the generated dashboard.
const domain = readFileSync(new URL("./src/domain.spx", import.meta.url), "utf8");
const marker = '@id("fieldwork.valid_reading")', end = '\n@id("fieldwork.main")';
const dashboardSource = source.toString("utf8");
assert.equal(domain.split(marker).length, 2);
assert.equal(dashboardSource.split(marker).length, 2);
const shared = domain.slice(domain.indexOf(marker));
assert.ok(shared.includes(end));
assert.equal(shared.slice(0, shared.indexOf(end)), dashboardSource.slice(dashboardSource.indexOf(marker)),
  "dashboard rules differ from the domain module");

const errors = [];
const watch = (page, name) => {
  page.setDefaultTimeout(20_000);
  page.on("pageerror", error => errors.push(name + ": " + error));
  return page;
};

// Each person has a separate browser context, so no cookie or storage is shared.
async function dashboard(browser) {
  const root = mkdtempSync(join(tmpdir(), "semaprax-field-browser-")), data = join(root, "data");
  const email = name => name + "@example.test";
  const account = (name, team, role = {}) =>
    ({ email: email(name), active: true, admin: false, supervisor: false, team, ...role, password: password(email(name)) });
  let desk;
  try {
    succeed(site, ["--init-account", "--data", data], JSON.stringify(account("admin", 0, { admin: true })));
    desk = await start(site, data, GUARDS);
    const create = async (user, entity, row) => {
      const reply = await desk.create(user, entity, row);
      assert.equal(reply.status, 201, entity + ": " + reply.text);
      return String(reply.value.id);
    };
    const admin = await desk.signIn(email("admin")), ids = {};
    for (const [name, team, role] of [["north", 1, { supervisor: true }], ["nora", 1, { supervisor: true }],
      ["south", 2, { supervisor: true }], ["ana", 1], ["ben", 1], ["cy", 2]]) {
      ids[name] = await create(admin, "member", account(name, team, role));
    }
    const lead = await desk.signIn(email("north"));
    const pump = await create(lead, "assignment", { title: "Inspect pump", team: 1 });
    const device = {};
    for (const name of ["ana", "ben"])
      device[name] = await create(lead, "device", { label: name + " device", member_id: Number(ids[name]), team: 1 });

    const signIn = async (name, existing) => {
      const page = watch(await (existing ?? await browser.newContext()).newPage(), name);
      await page.goto(desk.url + "/");
      await page.getByLabel("email", { exact: true }).fill(email(name));
      await page.getByLabel("password", { exact: true }).fill(password(email(name)));
      await page.getByRole("button", { name: "Sign in", exact: true }).click();
      await page.getByRole("button", { name: "Sign out", exact: true }).waitFor();
      return page;
    };
    const sees = (page, text) => page.locator("#main").getByText(text, { exact: typeof text === "string" }).first().waitFor();
    const open = async (page, route, text) => { await page.goto(desk.url + "/#/" + route); await sees(page, text); };
    const button = (page, name) => page.getByRole("button", { name, exact: true });
    const alert = (page, text) => page.getByRole("alert").getByText(text).first().waitFor();

    // Keyboard only: Tab to the named control, then press one key on it.
    const press = async (page, target, key = "Enter") => {
      await target.waitFor();
      for (let step = 0; step < 100; step++) {
        if (await target.evaluate(node => node === document.activeElement)) return page.keyboard.press(key);
        await page.keyboard.press("Tab");
      }
      assert.fail("Tab does not reach " + target);
    };
    const heading = (page, level, name) => page.getByRole("heading", { level, name, exact: true }).waitFor();
    const cell = (scope, name) => scope.getByRole("cell", { name, exact: true });
    const decisions = page => page.getByRole("group", { name: "Observation actions", exact: true });
    // A completed action names its row, takes focus and leads on to the controls.
    const completions = page => page.getByRole("status").filter({ hasText: / completed for / });
    const completed = async (page, action, route) => {
      const note = completions(page);
      await note.waitFor();
      assert.equal(await note.textContent(), `${action} completed for Observation #${route.split("/").pop()}.`);
      assert.equal(await note.evaluate(node => node === document.activeElement), true, action + " confirmation is not focused");
      await page.keyboard.press("Tab");
      assert.equal(await page.evaluate(() => document.activeElement.matches("#main a, #main button, #main input")), true,
        "Tab does not continue to the row's controls");
    };
    // From the menu to both competing readings, without typing an address or ID.
    const compare = async page => {
      await press(page, page.locator("nav").getByRole("link", { name: "Assignment", exact: true }));
      await heading(page, 1, "Assignment list");
      const row = page.getByRole("row").filter({ has: cell(page, "Inspect pump") });
      await cell(row, "Conflict: choose one observation").waitFor();
      await press(page, row.getByRole("link", { name: "view", exact: true }));
      await heading(page, 1, "Assignment Inspect pump");
      await press(page, button(page, "View all Observation rows via assignment_id"));
      await heading(page, 1, "Observation list");
      await press(page, button(page, "List"));
      for (const name of ["Reading", "Condition", "Decision", "Submitted by"])
        await page.getByRole("columnheader", { name, exact: true }).waitFor();
      for (const [reading, condition, name] of [["100", "Normal", "ana"], ["240", "Attention", "ben"]]) {
        const entry = page.getByRole("row").filter({ has: cell(page, reading) });
        for (const text of [condition, "Pending", email(name)]) await cell(entry, text).waitFor();
      }
      await press(page, button(page, "Cards"), "Space");
      const readings = page.locator("#main").getByRole("link", { name: /^Reading \d+$/ });
      await readings.first().waitFor();
      assert.deepEqual((await readings.allTextContents()).sort(), ["Reading 100", "Reading 240"]);
    };
    const choose = async (page, reading) => {
      await press(page, page.locator("#main").getByRole("link", { name: "Reading " + reading, exact: true }));
      await heading(page, 2, "Reading " + reading);
    };

    const ana = await signIn("ana"), ben = await signIn("ben");
    const submit = async (page, name, reading, condition) => {
      const field = label => page.getByLabel(new RegExp("^" + label));
      await page.goto(desk.url + "/#/observation/new");
      await field("Assignment").selectOption(pump);
      await field("Device").selectOption(device[name]);
      await field("Submitted by").selectOption(ids[name]);
      await field("Team").fill("1");
      await field("Entry number").fill("0");
      await field("Reading").fill(reading);
      await field("Condition").selectOption(condition);
      await button(page, "Create").click();
      await page.waitForURL(/#\/observation\/\d+$/);
      await sees(page, "Needs review");
      return "observation/" + page.url().split("/").pop();
    };
    const first = await submit(ana, "ana", "100", "Normal");
    const second = await submit(ben, "ben", "240", "Attention");

    // Workers see the competing entry but cannot decide either one.
    await open(ben, first, "Reading 100");
    assert.equal(await button(ben, "Accept").count(), 0);
    await open(ben, second, "Reading 240");
    for (const name of ["Accept", "Reject"]) assert.equal(await button(ben, name).isDisabled(), true);
    // A worker can correct their own pending row; restore it for comparison.
    for (const reading of ["241", "240"]) {
      const form = ben.getByRole("form", { name: "Correct", exact: true });
      await form.getByLabel("Reading", { exact: true }).fill(reading);
      await form.getByRole("button", { name: "Correct", exact: true }).click();
      await sees(ben, "Reading " + reading);
      await completed(ben, "Correct", second);
    }
    await compare(ben);
    await choose(ben, 100);
    assert.equal(await decisions(ben).count(), 0);
    assert.equal(await ben.getByRole("link", { name: "Edit", exact: true }).count(), 0);

    // The server refuses a correction that the page does not offer.
    const correct = async (user) => desk.send("POST", "/api/" + first + "/actions/correct/guarded",
      { ...(await desk.prepare(user)), "x-semaprax-if-row": await desk.tag(lead, "/api/" + first) }, { input_reading: 101 });
    assert.equal((await correct(await desk.signIn(email("ben")))).status, 403);

    const north = await signIn("north"), nora = await signIn("nora");
    await open(nora, first, "Reading 100");
    await compare(north);
    await choose(north, 100);
    await press(north, decisions(north).getByRole("button", { name: "Accept", exact: true }), "Space");
    await sees(north, "Accepted");
    await completed(north, "Accept", first);

    // A supervisor with a stale page is told, and the decision stands.
    await button(nora, "Reject").click();
    await alert(nora, "This row changed. Review the latest values before trying again.");
    await press(nora, button(nora, "Compare changes"));
    const changes = nora.getByRole("region", { name: "Stored changes", exact: true });
    await changes.getByRole("heading", { name: "Decision", exact: true }).waitFor();
    assert.deepEqual(await changes.locator("dt").allTextContents(), ["When opened", "Latest"]);
    assert.deepEqual((await changes.locator("dd").allTextContents()).map(text => JSON.parse(text)), ["Pending", "Accepted"]);
    assert.equal(await completions(nora).count(), 0);
    await nora.reload();
    await sees(nora, "Accepted");

    // The second acceptance is refused until the first is withdrawn.
    await open(north, second, "Reading 240");
    await sees(north, "Condition: needs attention");
    await button(north, "Accept").click();
    await alert(north, "Action unavailable. Refresh to see the current row.");
    assert.equal(await completions(north).count(), 0);
    await north.reload();
    await sees(north, "Needs review");
    await open(north, first, "Reading 100");
    // Leave while the refresh after a committed action is still in flight.
    // Its late reply must not announce anything or move focus.
    const rowUrl = desk.url + "/api/" + first;
    let release;
    const gate = new Promise(ok => { release = ok; });
    await north.route(rowUrl, async route => { await gate; await route.continue(); });
    const reached = north.waitForRequest(rowUrl, { timeout: 8000 });
    await button(north, "Reject").click();
    await reached;
    const menu = north.locator("nav").getByRole("link", { name: "Assignment", exact: true });
    await menu.click();
    await heading(north, 1, "Assignment list");
    await menu.focus();
    const late = north.waitForResponse(rowUrl);
    release();
    await (await late).finished();
    await north.evaluate(() => new Promise(ok => requestAnimationFrame(() => requestAnimationFrame(() => ok()))));
    assert.equal(await completions(north).count(), 0);
    assert.equal(await menu.evaluate(node => node === document.activeElement), true);
    await north.unroute(rowUrl);
    await open(north, first, "Rejected");
    assert.equal(await completions(north).count(), 0);
    await open(north, second, "Reading 240");
    await button(north, "Accept").click();
    await sees(north, "Accepted");
    await completed(north, "Accept", second);
    await open(north, "assignment/" + pump, "Settled");

    // Neither role in the other team can list or open these rows.
    for (const name of ["south", "cy"]) {
      const page = await signIn(name), user = await desk.signIn(email(name));
      // Reload so that text from the previous route cannot satisfy a check.
      const fresh = async (route, text) => {
        await page.goto(desk.url + "/#/" + route);
        await page.reload();
        await sees(page, text);
      };
      for (const route of [first, second, "assignment/" + pump, "device/" + device.ana]) {
        await fresh(route, / not found\./);
        assert.equal((await desk.get(user, "/api/" + route)).status, 404);
      }
      for (const entity of ["observation", "assignment", "device"]) {
        await fresh(entity, "No rows.");
        assert.deepEqual((await desk.get(user, "/api/" + entity)).value, []);
      }
      assert.deepEqual((await desk.get(user, "/api/observation?filter.assignment_id=" + pump)).value, []);
      assert.equal((await desk.get(user, "/api/" + first + "/history")).status, 404);
      assert.equal((await correct(user)).status, 404);
    }
    assert.equal((await desk.get(lead, "/api/" + first)).value.reading, 100);

    // Ana's queue syncs with this server through the signed-in browser session.
    // One reply is lost after the commit, and the supervisor then corrects the row.
    const meter = Number(await create(lead, "assignment", { title: "Read meter", team: 1 }));
    const member = Number(ids.ana);
    const spare = Number(await create(lead, "device", { label: "ana queue", member_id: member, team: 1 }));
    const context = ana.context(), page = watch(await context.newPage(), "live queue"), lost = [];
    await page.route("**/*", async route => {
      const { pathname } = new URL(route.request().url()), file = asset(pathname);
      if (file) return route.fulfill({ contentType: file.type, body: file.body });
      if (pathname === "/api/observation/once" && lost.length === 0) {
        lost.push((await route.fetch()).status());
        return route.abort();
      }
      return route.continue();
    });
    const reload = async () => {
      await page.goto(desk.url + "/queue-test");
      await page.evaluate(openQueue, { assignment: meter, device: spare, member });
    };
    const call = (name, ...args) => page.evaluate(([name, args]) => globalThis.queue[name](...args), [name, args]);
    const record = () => page.evaluate(() => localStorage.getItem("outbox"));
    const stored = async () => {
      const reply = await desk.get(lead, "/api/observation?filter.device_id=" + spare);
      assert.equal(reply.status, 200, reply.text);
      return reply.value.sort((a, b) => a.sequence - b.sequence);
    };
    const versions = rows => rows.map(row => [row.sequence, row.reading]);

    await reload();
    for (const reading of [80, 81]) assert.equal(await call("capture", reading), "stored");
    assert.equal(await call("sync"), "retry");
    assert.deepEqual(lost, [201]);
    const [sent, ...others] = await stored();
    assert.deepEqual([sent.sequence, sent.reading, others.length], [0, 80, 0]);
    // The supervisor replaces the value from the keyboard. History keeps the old one.
    await open(north, "observation/" + sent.id, "Reading 80");
    const replacement = north.getByLabel("Reading", { exact: true });
    await press(north, replacement, "8");
    await north.keyboard.type("0");
    assert.equal(await button(north, "Correct").isDisabled(), true);
    await north.getByRole("status").filter({ hasText: "Action requirements are not met." }).waitFor();
    await north.keyboard.press("Backspace");
    await north.keyboard.type("5");
    await north.keyboard.press("Enter");
    await heading(north, 2, "Reading 85");
    await completed(north, "Correct", "observation/" + sent.id);
    await sees(north, "reading: 80 → 85");
    assert.deepEqual(versions(await stored()), [[0, 85]]);

    await reload();
    assert.equal(await call("sync"), "conflict");
    const before = await record(), blocked = [[0, 80], [1, 81]];
    await context.setOffline(true);
    assert.equal(await call("keepBoth", 0), "retry");
    await context.setOffline(false);
    assert.equal(await call("keepBoth", 1), "stale");
    assert.equal(await record(), before);
    await reload();
    assert.deepEqual(await call("waiting"), blocked);

    // The choice is stored before any retry and does not touch the server.
    assert.equal(await call("keepBoth", 0), "kept");
    assert.deepEqual(versions(await stored()), [[0, 85]]);
    await reload();
    assert.deepEqual(await call("waiting"), [[1, 81], [2, 80]]);
    assert.equal(await call("keepBoth", 0), "stale");
    await context.setOffline(true);
    assert.equal(await call("sync"), "retry");
    await context.setOffline(false);
    assert.equal(await call("sync"), "synced");
    await reload();
    assert.deepEqual(await call("waiting"), []);
    const rows = await stored();
    assert.deepEqual(versions(rows), [[0, 85], [1, 81], [2, 80]]);
    assert.equal(rows[0].id, sent.id);

    // The supervisor can review both versions in the generated dashboard.
    await open(north, "observation/" + rows[0].id, "Reading 85");
    await open(north, "observation/" + rows[2].id, "Reading 80");
    await open(north, "assignment/" + meter, "Conflict: choose one observation");
    const activate = async active => {
      const reply = await desk.put(lead, "/api/member/" + member,
        { email: email("ana"), active, admin: false, supervisor: false, team: 1 });
      assert.equal(reply.status, 200, reply.text);
    };
    const identity = { assignment: meter, device: spare, member };
    const openPeer = async () => {
      const peer = watch(await context.newPage(), "assignment peer");
      await peer.route("**/*", route => {
        const file = asset(new URL(route.request().url()).pathname);
        return file ? route.fulfill({ contentType: file.type, body: file.body }) : route.continue();
      });
      await peer.goto(desk.url + "/queue-test");
      await peer.evaluate(openQueue, identity);
      return peer;
    };
    await assignmentScenario({ page, context, reload, call, record, stored, meter,
      activate, openPeer, signIn: () => signIn("ana", context) });
    await twoTabs({ first: page, context, url: desk.url, identity, record, stored });

    // Even a supervisor with write permission cannot sync another user's
    // queue through a session change after the queue was opened.
    assert.equal(await call("capture", 94), "stored");
    const kept = await record(), prior = await stored();
    await context.clearCookies();
    await signIn("north", context);
    assert.equal(await call("sync"), "sign-in");
    assert.deepEqual(await stored(), prior);
    assert.equal(await record(), kept);
    await context.clearCookies();
    await signIn("ben", context);
    await page.goto(desk.url + "/queue-test");
    await assert.rejects(page.evaluate(openQueue, { ...identity, member: Number(ids.ben) }), /another worker/);
    assert.equal(await page.evaluate(() => "queue" in globalThis), false);
    assert.equal(await record(), kept);
    await context.clearCookies();
    await signIn("ana", context);
    await reload();
    assert.equal(await record(), kept);
    await wrongSuccess({ page, call, record, stored, kept, prior });
    assert.equal(await call("sync"), "synced");
    assert.deepEqual(await call("waiting"), []);
    assert.deepEqual((await stored()).map(row => row.reading), [...prior.map(row => row.reading), 94]);
  } finally {
    await desk?.stop();
    rmSync(root, { recursive: true, force: true });
  }
}

// A 201 is a success only as the reply to the write itself. `page` is the open
// live queue holding one unsent reading, `kept` is its stored record and
// `prior` the server rows. The reading is still queued on return, and the
// server holds it once, so the caller's ordinary retry acknowledges it.
async function wrongSuccess({ page, call, record, stored, kept, prior }) {
  const path = name => url => url.pathname === name;
  const csrf = path("/api/session/csrf"), once = path("/api/observation/once"), list = path("/api/observation");
  const writes = [], note = request => { if (new URL(request.url()).pathname === "/api/observation/once") writes.push(request.method()); };
  const readings = async () => (await stored()).map(row => row.reading);
  page.on("request", note);
  try {
    // On the preflight: no write is sent and nothing leaves the queue.
    await page.route(csrf, route => route.fulfill({ status: 201, contentType: "application/json",
      headers: { "x-semaprax-create-ticket": "unissued" }, body: '{"token":"unissued"}' }));
    assert.equal(await call("sync"), "review");
    await page.unroute(csrf);
    assert.deepEqual(writes, []);
    assert.equal(await record(), kept);
    assert.deepEqual(await stored(), prior);

    // The server commits the write and its reply is lost.
    await page.route(once, async route => { await route.fetch(); return route.abort(); }, { times: 1 });
    assert.equal(await call("sync"), "retry");
    assert.equal(await record(), kept);
    const committed = [...prior.map(row => row.reading), 94];
    assert.deepEqual(await readings(), committed);

    // On the lookup: the retry and keep-both both leave the reading queued.
    const [[sequence]] = await call("waiting");
    await page.route(list, route => route.fulfill({ status: 201, contentType: "application/json", body: "[]" }));
    assert.equal(await call("sync"), "review");
    assert.equal(await call("keepBoth", sequence), "review");
    await page.unroute(list);
    assert.equal(await record(), kept);
    assert.deepEqual(await call("waiting"), [[sequence, 94]]);
    assert.deepEqual(await readings(), committed);
  } finally {
    page.off("request", note);
    for (const route of [csrf, once, list]) await page.unroute(route);
  }
}

// Static files for the blank queue page. Unknown paths return null.
function asset(path) {
  if (path === "/queue-test") return { type: "text/html", body: "<!doctype html><title>Queue test</title>" };
  const name = /^\/web\/([a-z.]+\.(?:js|wasm))$/.exec(path)?.[1];
  const modules = ["/test-device.mjs", "/test-assignments.mjs", "/browser-assignments.mjs", "/browser-fetch.mjs"];
  const file = name ? join(web, name) : modules.includes(path) ? new URL("." + path, import.meta.url) : null;
  if (!file || !existsSync(file)) return null;
  return { type: name?.endsWith(".wasm") ? "application/wasm" : "text/javascript", body: readFileSync(file) };
}

// Runs in the page, so it can use nothing from this module's scope. The record
// adapter is test scaffolding over localStorage. With a live identity it uses
// the page's signed-in session and the server's HTTP contract. With no options,
// or with `scripted`, it posts to the scripted receiver.
//
// options: { assignment, device, member, team, legacy, interrupt, scripted }.
// `legacy` is the known prior owner { device, member, team } of a format 1 or 2
// record, supplied by the operator. It is never derived from the session.
// `interrupt` fails the first outbox write before any stored byte changes.
//
// Every operation that can write the outbox runs under one exclusive Web Lock
// shared by the origin, including opening (which may upgrade) and a capture
// made through the assignment snapshot. The lock name carries no identity.
// Keep it equal to OUTBOX_LOCK below.
async function openQueue(options) {
  // A refused open must not leave an earlier identity's queue reachable.
  delete globalThis.queue;
  const live = options && !options.scripted ? options : null;
  const { assignment = 1, device = 7, member = 3, team = 1, legacy = null, interrupt = false } = options ?? {};
  if (!globalThis.isSecureContext || !navigator.locks) throw new Error("Web Locks are unavailable on this page");
  const { instantiateBytes } = await import("/web/semaprax.bindings.js");
  const { openDevice } = await import("/test-device.mjs");
  const { functions } = await instantiateBytes(new Uint8Array(await (await fetch("/web/app.wasm")).arrayBuffer()));
  const owner = value => ({ device: BigInt(value.device), member: BigInt(value.member), team: BigInt(value.team) });

  let holding = false, loaded = false, seen = null, failNext = interrupt;
  const locked = run => navigator.locks.request("fieldwork.outbox", { mode: "exclusive" }, async () => {
    holding = true;
    try { return await run(); } finally { holding = false; }
  });
  // `seen` is the exact text this page last loaded or stored. A write is
  // refused unless the stored text still equals it and the lock is held, so
  // another tab's commit is never overwritten, also after an awaited reply.
  const storage = {
    read() {
      const text = localStorage.getItem("outbox");
      if (!loaded) { loaded = true; seen = text; }
      return text;
    },
    write(text) {
      if (!holding) throw new Error("outbox write outside the exclusive lock");
      if (failNext) { failNext = false; throw new Error("interrupted write"); }
      if (!loaded || localStorage.getItem("outbox") !== seen) throw new Error("stale outbox: the stored record changed");
      localStorage.setItem("outbox", text);
      seen = text;
    },
  };
  const identity = owner({ device, member, team });
  const queue = await locked(() => openDevice(functions, storage, identity, legacy && owner(legacy)));
  const conditions = ["Unknown", "Normal", "Attention"];
  const request = (path, options = {}) => fetch(path, { ...options, signal: AbortSignal.timeout(10000),
    cache: "no-store", mode: "same-origin", redirect: "error" });
  const pinned = async () => {
    const reply = await request("/api/session");
    const pin = reply.headers.get("x-semaprax-session");
    if (reply.status !== 200 || !pin) return null;
    const user = await reply.json();
    if (user.id !== member || user.team !== team) return null;
    return { "x-semaprax-session": pin };
  };
  const transport = live ? {
    submit: async item => {
      const headers = await pinned();
      if (!headers) return 401;
      const csrf = await request("/api/session/csrf", { headers: { ...headers, "x-semaprax-create-for": "observation" } });
      // The checked preflight rule decides. Only its 200 reaches the write, and
      // a refused or missing rule is reported as a reply that needs review.
      const gate = functions["fieldwork.sync.preflight"]?.(BigInt(csrf.status));
      const proceed = gate?.ok ? Number(gate.value) : 422;
      if (proceed !== 200) return proceed;
      headers["x-csrf-token"] = (await csrf.json()).token;
      headers["x-semaprax-create-ticket"] = csrf.headers.get("x-semaprax-create-ticket");
      headers["content-type"] = "application/json";
      return (await request("/api/observation/once", { method: "POST", headers, body: JSON.stringify({
        assignment_id: Number(item.assignment), device_id: device, member_id: member, team, sequence: Number(item.sequence),
        reading: Number(item.reading), condition: conditions[Number(item.condition)], verdict: "Pending",
      }) })).status;
    },
    lookup: async sequence => {
      const headers = await pinned();
      if (!headers) return { status: 401, row: null };
      const reply = await request("/api/observation?filter.device_id=" + device, { headers });
      const row = reply.status === 200 ? (await reply.json()).find(row => BigInt(row.sequence) === sequence) : null;
      return { status: reply.status, row: row ? { assignment: BigInt(row.assignment_id), reading: BigInt(row.reading),
        condition: BigInt(conditions.indexOf(row.condition)) } : null };
    },
  } : {
    submit: async () => { try { return (await fetch("/receive", { method: "POST" })).status; } catch { return 0; } },
    lookup: async () => ({ status: 0, row: null }),
  };
  let assignments;
  if (live) {
    const { openBrowserAssignments } = await import("/browser-assignments.mjs");
    assignments = openBrowserAssignments(functions, queue, identity);
  }
  // The snapshot receives the unwrapped queue, so its capture takes the lock
  // once here rather than a second time inside.
  globalThis.queue = {
    ...(live && {
      refresh: () => assignments.refresh(),
      list: () => assignments.list(),
      captureAssignment: (id, reading) => locked(() => assignments.capture(id, reading)),
      mismatch: () => assignments.mismatch(),
      interrupt: () => assignments.interrupt(),
    }),
    capture: (reading, entryTeam = team) => locked(() =>
      queue.capture({ assignment: BigInt(assignment), team: BigInt(entryTeam), reading: BigInt(reading), condition: 1n })),
    readings: () => queue.pending().map(item => Number(item.reading)),
    waiting: () => queue.pending().map(item => [Number(item.sequence), Number(item.reading)]),
    keepBoth: sequence => locked(() => queue.keepBoth(BigInt(sequence), transport)),
    sync: () => locked(() => queue.sync(transport)),
  };
}

const OUTBOX_LOCK = "fieldwork.outbox";

// Runs in the page. Rewrites a current record as format 2, which names the
// device but neither worker nor team, with the seal that format used.
async function legacyRecord(text) {
  const { instantiateBytes } = await import("/web/semaprax.bindings.js");
  const { functions } = await instantiateBytes(new Uint8Array(await (await fetch("/web/app.wasm")).arrayBuffer()));
  const { state, device, slots } = JSON.parse(text);
  const seal = ["2", state, device, ...slots].map(BigInt).reduce((sum, item) => {
    const result = functions["fieldwork.seal.step"](sum, item);
    if (!result.ok) throw new Error("seal step refused");
    return result.value;
  }, 1n);
  return JSON.stringify({ format: "2", state, device, slots, seal: String(seal) }) + "\n";
}

// Two tabs of one signed-in worker share the origin's outbox record. `first`
// is an open queue page in `context` with its static routes installed, and
// `identity` is the live argument of openQueue. Nothing is pending on entry.
// One reply is lost after the server commits. No reading may be lost or sent twice.
async function twoTabs({ first, context, url, identity, record, stored }) {
  const second = watch(await context.newPage(), "second tab");
  const once = "**/api/observation/once";
  const load = async tab => { await tab.goto(url + "/queue-test"); await tab.evaluate(openQueue, identity); };
  const call = (tab, name, ...args) => tab.evaluate(([name, args]) => globalThis.queue[name](...args), [name, args]);
  // The outcome is awaited later; an early refusal must still reach that await.
  const started = promise => { promise.catch(() => {}); return promise; };
  const versions = async () => (await stored()).map(row => [row.sequence, row.reading]);
  const revision = text => BigInt(JSON.parse(text).revision);
  try {
    await second.route("**/*", route => {
      const file = asset(new URL(route.request().url()).pathname);
      return file ? route.fulfill({ contentType: file.type, body: file.body }) : route.continue();
    });
    const before = await versions(), base = before.at(-1)[0] + 1;
    await load(first);
    await load(second);
    assert.deepEqual(await call(first, "waiting"), []);
    const zero = await record();

    // Both tabs loaded the same bytes. The second commits, so the first is stale.
    assert.equal(await call(second, "captureAssignment", identity.assignment, 90), "stored");
    const one = await record();
    assert.equal(revision(one), revision(zero) + 1n);
    for (const key of ["member", "team", "device"]) assert.equal(JSON.parse(one)[key], String(identity[key] ?? 1));
    await assert.rejects(call(first, "capture", 91), /stale outbox/);
    assert.equal(await record(), one);
    assert.deepEqual(await versions(), before);
    await load(first);
    assert.deepEqual(await call(first, "waiting"), [[base, 90]]);

    // The first tab syncs. The server commits 90 and the reply is held, so the
    // tab keeps the lock across its await. The second tab's capture queues
    // behind it instead of writing in between.
    let release, reached;
    const gate = new Promise(ok => { release = ok; }), arrived = new Promise(ok => { reached = ok; });
    await first.route(once, async route => {
      reached((await route.fetch()).status());
      await gate;
      return route.abort();
    }, { times: 1 });
    const syncing = started(call(first, "sync"));
    assert.equal(await Promise.race([arrived, syncing]), 201);
    const capturing = started(call(second, "capture", 92));
    await second.waitForFunction(async name => {
      const { held, pending } = await navigator.locks.query();
      return held.some(lock => lock.name === name && lock.mode === "exclusive") && pending.some(lock => lock.name === name);
    }, OUTBOX_LOCK);
    assert.equal(await record(), one);
    release();
    // The reply is lost, so nothing is acknowledged and 90 stays queued.
    assert.equal(await syncing, "retry");
    assert.equal(await capturing, "stored");
    const two = await record();
    assert.equal(revision(two), revision(one) + 1n);
    assert.deepEqual(await call(second, "waiting"), [[base, 90], [base + 1, 92]]);
    assert.deepEqual(await versions(), [...before, [base, 90]]);

    // A stale first tab must reopen before it can sync again.
    await assert.rejects(call(first, "sync"), /stale outbox/);
    assert.equal(await record(), two);
    assert.deepEqual(await versions(), [...before, [base, 90]]);

    // After an explicit reload the retry matches 90 on the server and sends 92 once.
    await load(first);
    assert.deepEqual(await call(first, "waiting"), [[base, 90], [base + 1, 92]]);
    assert.equal(await call(first, "sync"), "synced");
    const three = await record(), after = [...before, [base, 90], [base + 1, 92]];
    assert.deepEqual(await versions(), after);

    // Now the second tab is the stale one, and a sync from it sends nothing again.
    await assert.rejects(call(second, "capture", 93), /stale outbox/);
    assert.equal(await record(), three);
    await load(second);
    assert.deepEqual(await call(second, "waiting"), []);
    assert.equal(await call(second, "sync"), "synced");
    assert.equal(await record(), three);
    assert.deepEqual(await versions(), after);
  } finally {
    await first.unroute(once);
    await second.close();
  }
}

async function queue(browser) {
  // The receiver scripts reply codes only. It stores and decides nothing.
  const replies = [201, 503];
  const server = createServer((req, res) => {
    if (req.method === "POST" && req.url === "/receive") return res.writeHead(replies.shift() ?? 201).end();
    const file = asset(req.url);
    if (!file) return res.writeHead(404).end();
    res.writeHead(200, { "content-type": file.type }).end(file.body);
  });
  await new Promise((ok, fail) => server.once("error", fail).listen(0, "127.0.0.1", ok));
  const context = await browser.newContext();
  try {
    const page = watch(await context.newPage(), "queue");
    await page.goto(`http://127.0.0.1:${server.address().port}/queue-test`);
    const reload = async () => { await page.reload(); await page.evaluate(openQueue); };
    const readings = () => page.evaluate(() => globalThis.queue.readings());
    const capture = (...args) => page.evaluate(values => globalThis.queue.capture(...values), args);
    const sync = () => page.evaluate(() => globalThis.queue.sync());
    const expected = [100, 101, 102, 103, 104, 105, 106, 107];
    await page.evaluate(openQueue);

    await context.setOffline(true);
    assert.equal(await capture(1, 2), "not-allowed");
    for (const reading of expected) assert.equal(await capture(reading), "stored");
    assert.equal(await capture(999), "full");
    assert.equal(await sync(), "retry");
    // No service worker exists, so the page itself needs a connection to load.
    await context.setOffline(false);
    await reload();
    assert.deepEqual(await readings(), expected);

    // One confirmed entry leaves the queue. The refused one stays.
    assert.equal(await sync(), "retry");
    await reload();
    assert.deepEqual(await readings(), expected.slice(1));

    // A damaged record is refused and left for recovery.
    const good = await page.evaluate(() => localStorage.getItem("outbox"));
    const damaged = good.replace(/"state":"\d+"/, '"state":"2147483648"');
    assert.notEqual(damaged, good);
    await page.evaluate(text => localStorage.setItem("outbox", text), damaged);
    await assert.rejects(reload(), /seal mismatch/);
    assert.equal(await page.evaluate(() => localStorage.getItem("outbox")), damaged);
    await page.evaluate(text => localStorage.setItem("outbox", text), good);

    // An earlier format names the device only. Opening it as the signed-in
    // identity is refused: the prior owner is never guessed.
    const record = () => page.evaluate(() => localStorage.getItem("outbox"));
    const open = async options => { await page.reload(); await page.evaluate(openQueue, { scripted: true, ...options }); };
    const unopened = async text => {
      assert.equal(await record(), text);
      assert.equal(await page.evaluate(() => "queue" in globalThis), false);
    };
    const prior = { device: 7, member: 3, team: 1 }, waiting = expected.slice(1);
    const legacy = await page.evaluate(legacyRecord, good);
    await page.evaluate(text => localStorage.setItem("outbox", text), legacy);
    await assert.rejects(reload(), /legacy owner/);
    await unopened(legacy);
    // A supplied owner must be this worker and team, on the stored device.
    await assert.rejects(open({ legacy: { ...prior, member: 4 } }), /another worker/);
    await unopened(legacy);
    await assert.rejects(open({ legacy: { ...prior, team: 2 } }), /another worker/);
    await unopened(legacy);
    await assert.rejects(open({ device: 8, legacy: { ...prior, device: 8 } }), /another device/);
    await unopened(legacy);
    // An interrupted upgrade leaves the old record, and the next attempt converts it.
    await assert.rejects(open({ legacy: prior, interrupt: true }), /interrupted write/);
    await unopened(legacy);
    await open({ legacy: prior });
    assert.deepEqual(await readings(), waiting);
    const upgraded = await record(), owned = JSON.parse(upgraded), old = JSON.parse(legacy);
    assert.deepEqual([owned.format, owned.device, owned.member, owned.team, owned.revision], ["3", "7", "3", "1", "1"]);
    assert.deepEqual([owned.state, owned.slots], [old.state, old.slots]);
    // The current format carries its owner, so reopening needs no recovery
    // input and rewrites nothing. Drift in any part of the identity is refused.
    await reload();
    assert.deepEqual(await readings(), waiting);
    assert.equal(await record(), upgraded);
    for (const [drift, refusal] of [[{ member: 4 }, /another worker/], [{ team: 2 }, /another worker/], [{ device: 8 }, /another device/]]) {
      await assert.rejects(open(drift), refusal);
      await unopened(upgraded);
      // A recovery owner cannot override the owner the record already names.
      await assert.rejects(open({ ...drift, legacy: { ...prior, ...drift } }), refusal);
      await unopened(upgraded);
    }

    await reload();
    assert.equal(await sync(), "synced");
    await reload();
    assert.deepEqual(await readings(), []);
  } finally {
    await context.close();
    server.closeAllConnections();
    await new Promise(ok => server.close(ok));
  }
}

const browser = await chromium.launch({ headless: true, ...(executable && { executablePath: executable }) });
try {
  await queue(browser);
  await dashboard(browser);
  assert.deepEqual(errors, []);
  console.log(JSON.stringify({ status: "passed", chromium: browser.version(), synthetic: true }));
} finally {
  await browser.close();
}
