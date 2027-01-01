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
    await assignmentScenario({ page, context, reload, call, record, stored, meter,
      activate, signIn: () => signIn("ana", context) });
  } finally {
    await desk?.stop();
    rmSync(root, { recursive: true, force: true });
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

// Runs in the page. The record adapter is test scaffolding over localStorage.
// With a live identity it uses the page's signed-in session and the server's
// HTTP contract. Otherwise it posts to the scripted receiver.
async function openQueue(live) {
  const { instantiateBytes } = await import("/web/semaprax.bindings.js");
  const { openDevice } = await import("/test-device.mjs");
  const { functions } = await instantiateBytes(new Uint8Array(await (await fetch("/web/app.wasm")).arrayBuffer()));
  const storage = { read: () => localStorage.getItem("outbox"), write: text => localStorage.setItem("outbox", text) };
  const { assignment, device, member } = live ?? { assignment: 1, device: 7, member: 3 };
  const queue = openDevice(functions, storage, { device: BigInt(device), member: BigInt(member), team: 1n });
  const conditions = ["Unknown", "Normal", "Attention"];
  const pinned = async () => ({ "x-semaprax-session": (await fetch("/api/session")).headers.get("x-semaprax-session") ?? "" });
  const transport = live ? {
    submit: async item => {
      const headers = await pinned();
      const csrf = await fetch("/api/session/csrf", { headers: { "x-semaprax-create-for": "observation" } });
      headers["x-csrf-token"] = (await csrf.json()).token;
      headers["x-semaprax-create-ticket"] = csrf.headers.get("x-semaprax-create-ticket");
      headers["content-type"] = "application/json";
      return (await fetch("/api/observation/once", { method: "POST", headers, body: JSON.stringify({
        assignment_id: Number(item.assignment), device_id: device, member_id: member, team: 1, sequence: Number(item.sequence),
        reading: Number(item.reading), condition: conditions[Number(item.condition)], verdict: "Pending",
      }) })).status;
    },
    lookup: async sequence => {
      const reply = await fetch("/api/observation?filter.device_id=" + device, { headers: await pinned() });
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
    assignments = openBrowserAssignments(functions, queue, {
      device: BigInt(device), member: BigInt(member), team: 1n,
    });
  }
  globalThis.queue = {
    ...(live && {
      refresh: () => assignments.refresh(),
      list: () => assignments.list(),
      captureAssignment: (id, reading) => assignments.capture(id, reading),
      mismatch: () => assignments.mismatch(),
      interrupt: () => assignments.interrupt(),
    }),
    capture: (reading, team = 1) => queue.capture({ assignment: BigInt(assignment), team: BigInt(team), reading: BigInt(reading), condition: 1n }),
    readings: () => queue.pending().map(item => Number(item.reading)),
    waiting: () => queue.pending().map(item => [Number(item.sequence), Number(item.reading)]),
    keepBoth: sequence => queue.keepBoth(BigInt(sequence), transport),
    sync: () => queue.sync(transport),
  };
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
