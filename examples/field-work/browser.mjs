// Opt-in synthetic browser regression for the generated dashboard and Wasm.
//   node browser.mjs WEB_PACKAGE DASHBOARD_SITE PLAYWRIGHT_PACKAGE [CHROMIUM]
// It uses an installed Playwright, never downloads one, and stays on loopback.
// Every screen and decision under test is generated from .spx source.
import assert from "node:assert/strict";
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

    const signIn = async name => {
      const page = watch(await (await browser.newContext()).newPage(), name);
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

    const ana = await signIn("ana"), ben = await signIn("ben");
    const submit = async (page, name, reading, condition) => {
      const field = label => page.getByLabel(new RegExp("^" + label));
      await page.goto(desk.url + "/#/observation/new");
      await field("assignment_id").selectOption(pump);
      await field("device_id").selectOption(device[name]);
      await field("member_id").selectOption(ids[name]);
      await field("team").fill("1");
      await field("sequence").fill("0");
      await field("reading").fill(reading);
      await field("condition").selectOption(condition);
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
    assert.equal(await button(ben, "Accept").isDisabled(), true);

    const north = await signIn("north"), nora = await signIn("nora");
    await open(north, "assignment/" + pump, "Conflict: choose one observation");
    await open(nora, first, "Reading 100");
    await open(north, first, "Reading 100");
    await button(north, "Accept").click();
    await sees(north, "Accepted");

    // A supervisor with a stale page is told, and the decision stands.
    await button(nora, "Reject").click();
    await alert(nora, "This row changed. Review the latest values before trying again.");
    await nora.reload();
    await sees(nora, "Accepted");

    // The second acceptance is refused until the first is withdrawn.
    await open(north, second, "Reading 240");
    await sees(north, "Condition: needs attention");
    await button(north, "Accept").click();
    await alert(north, "Action unavailable. Refresh to see the current row.");
    await north.reload();
    await sees(north, "Needs review");
    await open(north, first, "Reading 100");
    await button(north, "Reject").click();
    await sees(north, "Rejected");
    await open(north, second, "Reading 240");
    await button(north, "Accept").click();
    await sees(north, "Accepted");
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
    }
  } finally {
    await desk?.stop();
    rmSync(root, { recursive: true, force: true });
  }
}

// Runs in the page. The record adapter is test scaffolding over localStorage.
async function openQueue() {
  const { instantiateBytes } = await import("/web/semaprax.bindings.js");
  const { openDevice } = await import("/test-device.mjs");
  const { functions } = await instantiateBytes(new Uint8Array(await (await fetch("/web/app.wasm")).arrayBuffer()));
  const storage = { read: () => localStorage.getItem("outbox"), write: text => localStorage.setItem("outbox", text) };
  const queue = openDevice(functions, storage, { device: 7n, member: 3n, team: 1n });
  globalThis.queue = {
    capture: (reading, team = 1) => queue.capture({ assignment: 1n, team: BigInt(team), reading: BigInt(reading), condition: 1n }),
    readings: () => queue.pending().map(item => Number(item.reading)),
    sync: () => queue.sync({
      submit: async () => { try { return (await fetch("/receive", { method: "POST" })).status; } catch { return 0; } },
      lookup: async () => ({ status: 0, row: null }),
    }),
  };
}

async function queue(browser) {
  // The receiver scripts reply codes only. It stores and decides nothing.
  const replies = [201, 503];
  const server = createServer((req, res) => {
    if (req.method === "POST" && req.url === "/receive") return res.writeHead(replies.shift() ?? 201).end();
    if (req.url === "/") return res.writeHead(200, { "content-type": "text/html" }).end("<!doctype html><title>Queue test</title>");
    const name = /^\/web\/([a-z.]+\.(?:js|wasm))$/.exec(req.url)?.[1];
    const file = name ? join(web, name) : req.url === "/test-device.mjs" ? new URL("./test-device.mjs", import.meta.url) : null;
    try {
      const body = readFileSync(file);
      res.writeHead(200, { "content-type": name?.endsWith(".wasm") ? "application/wasm" : "text/javascript" }).end(body);
    } catch { res.writeHead(404).end(); }
  });
  await new Promise((ok, fail) => server.once("error", fail).listen(0, "127.0.0.1", ok));
  const context = await browser.newContext();
  try {
    const page = watch(await context.newPage(), "queue");
    await page.goto(`http://127.0.0.1:${server.address().port}/`);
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
