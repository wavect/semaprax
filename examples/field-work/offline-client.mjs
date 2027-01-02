// Opt-in browser regression for the generated offline readings client (#4198).
//   node offline-client.mjs ABSOLUTE_SITE ABSOLUTE_PLAYWRIGHT ABSOLUTE_EMPTY_SCRATCH ABSOLUTE_UPDATED_SITE
// The site is generated from dashboard.spx. The browser profile and server data
// live in the scratch directory. Everything stays on loopback.
//
// The worker's steps all go through the generated screen. The HTTP driver only
// seeds accounts, assignments and a competing reading, changes the worker's
// access and reads back what the server stored. Injected faults interrupt
// writes and drop the reply to a submission the server already committed.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, readdirSync, rmSync } from "node:fs";
import { createRequire } from "node:module";
import { createServer } from "node:net";
import { isAbsolute, join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { Desk, GUARDS, password, succeed } from "../support-desk/client.mjs";

const values = process.argv.slice(2);
if (values.length !== 4 || !values.every(isAbsolute)) {
  console.error("usage: node offline-client.mjs ABSOLUTE_SITE ABSOLUTE_PLAYWRIGHT ABSOLUTE_EMPTY_SCRATCH ABSOLUTE_UPDATED_SITE");
  process.exit(2);
}
const [site, playwright, scratch, updated] = values;
assert.ok(existsSync(scratch) && readdirSync(scratch).length === 0, "scratch must be an existing empty directory");
const { chromium } = createRequire(import.meta.url)(playwright);

const TEXT = {
  ready: "Ready for offline use", empty: "No queued readings", sent: "All readings synced",
  held: "Access on hold. Sign in and refresh assignments.", retry: "Connection interrupted. Retry when online.",
  conflict: "Different readings share this number.", stale: "Queue changed. Unlock again.",
  error: "Cannot open or save this queue.", copied: "Both readings kept. Sync to submit the local copy.",
};
const PUMP = "Inspect pump", METER = "Read meter";
const profile = join(scratch, "profile"), data = join(scratch, "data");
const email = name => name + "@example.test";
const account = (name, team, role = {}) =>
  ({ email: email(name), active: true, admin: false, supervisor: false, team, ...role, password: password(email(name)) });
const desks = new Set(), contexts = new Set();

async function until(read, accept, what, ms = 15_000) {
  for (const end = Date.now() + ms; ;) {
    const value = await read();
    if (accept(value)) return value;
    if (Date.now() > end) assert.fail(what + ": " + JSON.stringify(value));
    await sleep(50);
  }
}
const freePort = () => new Promise((ok, fail) => {
  const probe = createServer();
  probe.once("error", fail).listen(0, "127.0.0.1", () => { const { port } = probe.address(); probe.close(() => ok(port)); });
});
// A chosen port, so a server restart keeps the browser origin and its storage.
function serve(port, root = site) {
  return new Promise((resolve, reject) => {
    const child = spawn(process.execPath, [join(root, "server.mjs"), "--host", "127.0.0.1", "--port", String(port),
      "--data", data, "--pin-assets", "--offline-shell", ...GUARDS], { stdio: ["ignore", "pipe", "pipe", "ipc"] });
    const desk = new Desk(child, `http://127.0.0.1:${port}`);
    desks.add(desk);
    let output = "";
    const timer = setTimeout(() => { child.kill(); reject(new Error("startup timeout: " + output)); }, 15_000);
    const read = text => {
      output += text;
      if (output.includes(`listening on ${desk.url}/`)) { clearTimeout(timer); resolve(desk); }
    };
    child.stdout.on("data", read);
    child.stderr.on("data", read);
    child.once("close", code => { clearTimeout(timer); reject(new Error(`exit ${code}: ${output}`)); });
  });
}
async function launch(options = {}) {
  const context = await chromium.launchPersistentContext(profile, { headless: true, ...options });
  contexts.add(context);
  return context;
}

// ---- The generated screen, by role and accessible name only. ----
const panel = page => page.getByRole("region", { name: "Offline readings", exact: true });
const button = (scope, name) => scope.getByRole("button", { name, exact: true });
const field = (page, name) => panel(page).getByLabel(name, { exact: true });
const press = (page, name) => button(panel(page), name).click();
const message = (page, text) => panel(page).getByText(text, { exact: true }).first();
const shows = (page, text) => message(page, text).waitFor();
const option = (page, title) => panel(page).locator("option").filter({ hasText: title });
const offered = (page, title) => option(page, title).first().waitFor({ state: "attached" });

async function openPage(context, origin) {
  const page = await context.newPage();
  page.setDefaultTimeout(20_000);
  await visit(page, origin);
  return page;
}
async function visit(page, origin) {
  const reply = await page.goto(origin + "/offline/");
  assert.equal(reply.status(), 200);
  await panel(page).waitFor();
  return reply;
}
async function signIn(page, name) {
  const enter = button(page, "Sign in"), leave = button(page, "Sign out");
  await enter.or(leave).first().waitFor();
  if (await leave.isVisible()) await leave.click();
  await enter.waitFor();
  await page.getByLabel("email", { exact: true }).fill(email(name));
  await page.getByLabel("password", { exact: true }).fill(password(email(name)));
  await enter.click();
  await leave.waitFor();
}
async function tryUnlock(page, device, key) {
  await field(page, "Device number").fill(device);
  await field(page, "Unlock key").fill(key);
  await press(page, "Unlock queue");
}
async function unlock(page, device, key) {
  await tryUnlock(page, device, key);
  await button(panel(page), "Lock queue").waitFor();
}
async function capture(page, title, reading, condition) {
  await field(page, "Assignment").selectOption({ label: title });
  await field(page, "Reading").fill(String(reading));
  await field(page, "Condition").selectOption({ label: condition });
  await press(page, "Queue reading");
}
// Queued entries are the list items or table rows that state a condition.
const entries = async page => (await panel(page).locator("li, tbody tr").allInnerTexts())
  .filter(text => /\b(Unknown|Normal|Attention)\b/.test(text));
// Waits for exactly these entries, in order. Each is a list of expected words.
const queued = (page, ...expected) => until(() => entries(page), found => found.length === expected.length &&
  expected.every((words, at) => words.every(word => new RegExp(`\\b${word}\\b`).test(found[at]))),
"queued readings differ from " + JSON.stringify(expected));

// Runs in the page. Everything script can read from this origin's storage.
async function storage() {
  const found = [Object.entries(localStorage), Object.entries(sessionStorage)];
  for (const { name } of await indexedDB.databases()) {
    const db = await new Promise((ok, fail) => {
      const opening = indexedDB.open(name);
      opening.onsuccess = () => ok(opening.result);
      opening.onerror = () => fail(opening.error);
    });
    for (const store of db.objectStoreNames) found.push([name, store, await new Promise((ok, fail) => {
      const reading = db.transaction(store).objectStore(store).getAll();
      reading.onsuccess = () => ok(reading.result);
      reading.onerror = () => fail(reading.error);
    })]);
    db.close();
  }
  return JSON.stringify(found);
}

const interruptWrite = page => page.evaluate(() => {
  const put = IDBObjectStore.prototype.put;
  IDBObjectStore.prototype.put = function (...args) {
    const request = put.apply(this, args);
    IDBObjectStore.prototype.put = put;
    request.addEventListener("success", () => this.transaction.abort());
    return request;
  };
});

// Fixture only. Seed the earlier encrypted document layout with the exact
// rows the worker captured. The generated unlock action performs migration.
async function recordVersion(page, device, key, legacy = false) {
  return page.evaluate(async ({ device, key, legacy }) => {
    const script = document.querySelector('script[type="module"][src$="app.js"]');
    const rt = await import(new URL("runtime.js", script.src).href);
    const record = await rt.openDeviceRecord("fieldwork.dashboard:observation:" + device, key);
    const doc = JSON.parse(record.text);
    if (legacy) {
      delete doc.revision;
      doc.format = 1;
      await record.replace(JSON.stringify(doc));
    }
    return [doc.format, doc.revision ?? 0, doc.pending.length];
  }, { device, key, legacy });
}

async function run() {
  // Trusted fixture: one team with a supervisor and two workers.
  succeed(site, ["--init-account", "--data", data], JSON.stringify(account("admin", 0, { admin: true })));
  const port = await freePort();
  let desk = await serve(port), lead;
  const origin = desk.url;
  const create = async (user, entity, row) => {
    const reply = await desk.create(user, entity, row);
    assert.equal(reply.status, 201, entity + ": " + reply.text);
    return reply.value.id;
  };
  const admin = await desk.signIn(email("admin"));
  await create(admin, "member", account("north", 1, { supervisor: true }));
  const ana = await create(admin, "member", account("ana", 1));
  await create(admin, "member", account("ben", 1));
  lead = await desk.signIn(email("north"));
  await create(lead, "assignment", { title: PUMP, team: 1 });
  const deviceId = await create(lead, "device", { label: "ana device", member_id: ana, team: 1 }), device = String(deviceId);
  const stored = async () => {
    const reply = await desk.get(lead, "/api/observation?filter.device_id=" + device);
    assert.equal(reply.status, 200, reply.text);
    return reply.value.sort((a, b) => a.sequence - b.sequence);
  };
  const readings = async () => (await stored()).map(row => row.reading);
  const activate = async active => {
    const reply = await desk.put(lead, "/api/member/" + ana,
      { email: email("ana"), active, admin: false, supervisor: false, team: 1 });
    assert.equal(reply.status, 200, reply.text);
  };

  // Save the shell and prepare the device. Storage starts at the confirmation.
  let context = await launch(), page = await openPage(context, origin);
  await signIn(page, "ana");
  await button(page, "Save offline copy").click();
  await page.getByRole("status").filter({ hasText: /Offline copy ready/ }).waitFor();
  await field(page, "Device number").fill(device);
  await press(page, "Prepare device");
  const recovery = field(page, "Recovery key");
  await recovery.waitFor();
  const key = await until(() => recovery.inputValue(), value => value !== "", "no recovery key");
  assert.match(key, /^[0-9a-f]{64}$/);
  assert.equal(await recovery.isEditable(), false, "the recovery key can be edited");
  assert.deepEqual(await page.evaluate(() => indexedDB.databases()), [], "storage was created before the key was confirmed");
  await press(page, "I saved my key");
  await shows(page, TEXT.ready);

  // Only an explicit refresh with a connection brings in a new assignment.
  const meter = await create(lead, "assignment", { title: METER, team: 1 });
  await context.setOffline(true);
  await visit(page, origin);
  await unlock(page, device, key);
  await shows(page, TEXT.empty);
  await press(page, "Refresh assignments");
  await shows(page, TEXT.retry);
  assert.equal(await option(page, METER).count(), 0);
  await context.setOffline(false);
  await press(page, "Refresh assignments");
  await offered(page, METER);
  await offered(page, PUMP);

  // Record two readings offline. Locking clears the screen and the key.
  const first = [PUMP, 80, "Normal"], second = [METER, 81, "Attention"];
  await context.setOffline(true);
  await capture(page, ...first);
  await queued(page, first);
  // Abort an offline replacement after the request succeeds. The UI
  // must refuse it and the preceding encrypted document must still open.
  const beforeAbort = await page.evaluate(storage);
  await interruptWrite(page);
  await capture(page, ...second);
  await shows(page, TEXT.stale);
  assert.equal(await page.evaluate(storage), beforeAbort);
  await unlock(page, device, key);
  await queued(page, first);
  await capture(page, ...second);
  await queued(page, first, second);
  const raw = await page.evaluate(storage);
  assert.ok(raw.includes("spx-device-v1"), "nothing was stored");
  for (const secret of [key, PUMP, METER, email("ana")]) assert.equal(raw.includes(secret), false, "storage exposes private text");
  await press(page, "Lock queue");
  await button(panel(page), "Unlock queue").waitFor();
  await queued(page);
  assert.equal(await field(page, "Unlock key").inputValue(), "");
  assert.deepEqual(await readings(), []);

  assert.deepEqual(await recordVersion(page, device, key, true), [1, 0, 2]);
  const legacy = await page.evaluate(storage);

  // Restart the browser with the network off and the server stopped.
  await context.close();
  await desk.stop();
  context = await launch({ offline: true });
  page = await openPage(context, origin);
  await tryUnlock(page, device, (key[0] === "0" ? "1" : "0") + key.slice(1));
  await shows(page, TEXT.error);
  await queued(page);
  await interruptWrite(page);
  await tryUnlock(page, device, key);
  await shows(page, TEXT.error);
  await queued(page);
  assert.equal(await page.evaluate(storage), legacy, "interrupted migration must preserve every byte");
  await unlock(page, device, key);
  await queued(page, first, second);
  assert.deepEqual(await recordVersion(page, device, key), [2, 1, 2]);
  await press(page, "Sync readings");
  await shows(page, TEXT.retry);
  await queued(page, first, second);

  // Reconnect. The server commits the first write but its reply is lost.
  desk = await serve(port, updated);
  lead = await desk.signIn(email("north"));
  await context.setOffline(false);
  await visit(page, origin);
  assert.equal(await page.title(), "Field work next");
  await signIn(page, "ana");
  await unlock(page, device, key);
  await queued(page, first, second);
  const lost = [];
  await context.route("**/api/observation/once", async route => {
    lost.push((await route.fetch()).status());
    await route.abort();
  }, { times: 1 });
  await press(page, "Sync readings");
  await shows(page, TEXT.retry);
  assert.deepEqual(lost, [201]);
  assert.deepEqual(await readings(), [80]);
  await queued(page, first, second);
  // The retry recognizes the committed reading and sends only the other one.
  await press(page, "Sync readings");
  await shows(page, TEXT.sent);
  await shows(page, TEXT.empty);
  assert.deepEqual(await readings(), [80, 81]);

  // The next sequence number is already taken by a different reading.
  const next = (await stored()).at(-1).sequence + 1;
  const taken = await create(lead, "observation", { assignment_id: meter, device_id: deviceId, member_id: ana, team: 1,
    sequence: next, reading: 90, condition: "Normal", verdict: "Pending" });
  const local = [METER, 91, "Attention"], behind = [PUMP, 92, "Unknown"];
  await capture(page, ...local);
  await queued(page, local);
  await capture(page, ...behind);
  await queued(page, local, behind);
  await press(page, "Sync readings");
  await shows(page, TEXT.conflict);
  await button(panel(page), "Keep both").waitFor();
  const details = await panel(page).innerText(), lower = details.toLowerCase();
  const mine = lower.indexOf("local reading"), theirs = lower.indexOf("server reading");
  assert.ok(mine >= 0 && theirs > mine, "conflict details are missing: " + details);
  assert.match(details.slice(mine, theirs), /\b91\b[^]*\bAttention\b|\bAttention\b[^]*\b91\b/);
  assert.match(details.slice(theirs), /\b90\b[^]*\bNormal\b|\bNormal\b[^]*\b90\b/);
  assert.deepEqual(await readings(), [80, 81, 90]);

  // Keeping both moves the local copy to the end and sends nothing by itself.
  await press(page, "Keep both");
  await shows(page, TEXT.copied);
  await queued(page, behind, local);
  assert.deepEqual(await readings(), [80, 81, 90]);
  await press(page, "Sync readings");
  await shows(page, TEXT.sent);
  await shows(page, TEXT.empty);
  const settled = await stored();
  assert.deepEqual(settled.map(row => [row.sequence, row.reading, row.condition]),
    [[next - 2, 80, "Normal"], [next - 1, 81, "Attention"], [next, 90, "Normal"], [next + 1, 92, "Unknown"], [next + 2, 91, "Attention"]]);
  assert.equal(settled[2].id, taken);

  // A second tab commits first. The outdated tab is refused and loses nothing.
  const kept = [METER, 93, "Normal"], other = await openPage(context, origin);
  await unlock(other, device, key);
  await capture(other, ...kept);
  await queued(other, kept);
  await capture(page, PUMP, 94, "Normal");
  await shows(page, TEXT.stale);
  await unlock(page, device, key);
  await queued(page, kept);
  await press(other, "Refresh assignments");
  await shows(other, TEXT.ready);
  const attempts = [];
  page.on("request", req => { if (req.url().endsWith("/observation/once")) attempts.push(req.method()); });
  await press(page, "Sync readings");
  await shows(page, TEXT.stale);
  assert.deepEqual(attempts, [], "a stale queue reached the server");
  await other.close();
  await visit(page, origin);
  await unlock(page, device, key);
  await queued(page, kept);

  // Another worker in this profile cannot submit the queue, even with its key.
  const before = await stored();
  await visit(page, origin);
  await signIn(page, "ben");
  await tryUnlock(page, device, key);
  await shows(page, TEXT.error);
  await queued(page);
  assert.equal(await button(panel(page), "Sync readings").count(), 0);
  assert.deepEqual(await stored(), before);

  // Revocation holds the assignments across a reload and keeps the reading.
  await visit(page, origin);
  await signIn(page, "ana");
  await unlock(page, device, key);
  await press(page, "Refresh assignments");
  await offered(page, METER);
  await message(page, TEXT.held).waitFor({ state: "hidden" });
  await activate(false);
  await press(page, "Sync readings");
  await shows(page, TEXT.held);
  assert.deepEqual(await stored(), before);
  await context.setOffline(true);
  await visit(page, origin);
  await unlock(page, device, key);
  await queued(page, kept.slice(1));
  for (const title of [PUMP, METER]) assert.equal(await option(page, title).count(), 0, "a held assignment is offered");

  // Restored access, a new sign-in and a refresh release the same reading once.
  await activate(true);
  await context.setOffline(false);
  await visit(page, origin);
  await signIn(page, "ana");
  await unlock(page, device, key);
  await press(page, "Refresh assignments");
  await offered(page, METER);
  await queued(page, kept);
  await press(page, "Sync readings");
  await shows(page, TEXT.sent);
  await shows(page, TEXT.empty);
  const final = await stored();
  assert.deepEqual(final.slice(0, -1), before);
  assert.deepEqual([final.at(-1).sequence, final.at(-1).reading, final.at(-1).assignment_id], [next + 3, 93, meter]);
  assert.ok(final.every(row => row.member_id === ana && row.verdict === "Pending"));
  return { status: "passed", chromium: context.browser()?.version() ?? null, observations: final.length, synthetic: true };
}

let deadline;
try {
  const late = new Promise((_, fail) => { deadline = setTimeout(() => fail(new Error("offline client regression timed out")), 240_000); });
  console.log(JSON.stringify(await Promise.race([run(), late])));
} finally {
  clearTimeout(deadline);
  for (const context of contexts) await context.close().catch(() => {});
  for (const desk of desks) await desk.stop();
  for (const path of [profile, data]) rmSync(path, { recursive: true, force: true });
}
