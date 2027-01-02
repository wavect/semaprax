// node workload.mjs WEB_PACKAGE DASHBOARD_SITE (Node.js 22+)
// Replays a synthetic two-team workload against the generated Wasm module and
// the generated server on loopback. It uses fresh temporary directories.
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { once } from "node:events";
import { closeSync, existsSync, fsyncSync, mkdtempSync, openSync, readFileSync, readSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { assignmentWorkload } from "./assignment-workload.mjs";
import { openDevice } from "./test-device.mjs";

assert.equal(process.argv.length, 4, "usage: node workload.mjs WEB_PACKAGE DASHBOARD_SITE");
const [web, site] = process.argv.slice(2).map(path => resolve(path));
const sourceOf = name => readFileSync(new URL(name, import.meta.url), "utf8");
const domain = sourceOf("./src/domain.spx"), dashboard = sourceOf("./dashboard.spx");

// The webapp projection takes one file. Keep its copy of the shared rules
// byte-identical to the module used by the browser and mobile builds.
function sharedRules(source, end) {
  const marker = '@id("fieldwork.valid_reading")';
  assert.equal(source.split(marker).length, 2);
  const tail = source.slice(source.indexOf(marker));
  return end ? tail.slice(0, tail.indexOf(end)) : tail;
}
const shared = sharedRules(domain, '\n@id("fieldwork.main")');
assert.ok(shared.includes("fn may_submit("));
assert.equal(sharedRules(dashboard), shared, "dashboard rules differ from the domain module");
const schema = await import(pathToFileURL(join(site, "schema.js")));
assert.equal(schema.sourceDigest, "sha256:" + createHash("sha256").update(dashboard).digest("hex"), "stale dashboard site");

const { instantiateBytes } = await import(pathToFileURL(join(web, "semaprax.bindings.js")));
const { functions } = await instantiateBytes(readFileSync(join(web, "app.wasm")));
const refused = (id, ...args) => {
  const result = functions[id](...args);
  assert.equal(result.ok, false, id + " accepted invalid input");
  assert.equal(result.status.domain_id, "semaprax.contract.v1");
  assert.equal(result.status.code, 1);
};

const root = mkdtempSync(join(tmpdir(), "semaprax-field-")), data = join(root, "data");
const password = randomBytes(24).toString("hex");
const conditions = ["Unknown", "Normal", "Attention"];
let server;

async function start() {
  const child = spawn(process.execPath, [join(site, "server.mjs"), "--host", "127.0.0.1", "--port", "0", "--data", data],
    { stdio: ["ignore", "pipe", "inherit", "ipc"] });
  server = { child, closed: once(child, "close") };
  server.base = await new Promise((ok, fail) => {
    let output = "";
    const timer = setTimeout(() => fail(new Error("server startup timed out")), 10000);
    child.once("error", fail);
    child.once("exit", () => { clearTimeout(timer); fail(new Error("server exited before startup")); });
    child.stdout.on("data", chunk => {
      output += chunk;
      const match = /listening on (http:\/\/127\.0\.0\.1:\d+)\//.exec(output);
      if (match) { clearTimeout(timer); ok(match[1] + "/api/"); }
    });
  });
}

async function stop() {
  if (!server) return;
  const { child, closed } = server;
  server = undefined;
  if (child.connected) child.send("semaprax.webapp.stop.v1");
  const timer = setTimeout(() => child.kill("SIGKILL"), 5000);
  try { await closed; } finally { clearTimeout(timer); }
}

async function request(method, path, { cookie, body } = {}) {
  const headers = cookie ? { cookie } : {};
  if (method !== "GET") {
    const seed = await request("GET", "session/csrf", { cookie });
    headers.cookie = [cookie, seed.cookie].filter(Boolean).join("; ");
    headers["x-csrf-token"] = seed.value.token;
    headers["content-type"] = "application/json";
  }
  const response = await fetch(server.base + path, {
    method, headers, body: body && JSON.stringify(body), redirect: "error", signal: AbortSignal.timeout(10000),
  });
  // Bound bytes before decoding or JSON parsing even for a faulty server.
  const chunks = []; let received = 0;
  for await (const chunk of response.body ?? []) {
    received += chunk.length;
    if (received > 262144) throw new Error("server response too large");
    chunks.push(chunk);
  }
  const text = new TextDecoder("utf-8", { fatal: true }).decode(Buffer.concat(chunks));
  const json = response.headers.get("content-type")?.startsWith("application/json");
  return { status: response.status, value: json && text ? JSON.parse(text) : text, cookie: response.headers.get("set-cookie")?.split(";")[0] };
}

async function expect(status, method, path, options) {
  const reply = await request(method, path, options);
  assert.equal(reply.status, status, method + " " + path + ": " + JSON.stringify(reply.value));
  return reply.value;
}

async function signIn(email) {
  const reply = await request("POST", "session", { body: { login: email, password } });
  assert.equal(reply.status, 200, "sign-in failed for " + email);
  return reply.cookie;
}

function fileStorage(path, beforeRename = () => {}) {
  return {
    read() {
      if (!existsSync(path)) return null;
      const file = openSync(path, "r"), data = Buffer.alloc(65537);
      try {
        let count = 0, n;
        while (count < data.length && (n = readSync(file, data, count, data.length - count, null)) > 0) count += n;
        if (count > 65536) throw new Error("device record too large");
        return new TextDecoder("utf-8", { fatal: true }).decode(data.subarray(0, count));
      } finally { closeSync(file); }
    },
    write(text) {
      const stage = path + ".tmp", file = openSync(stage, "w", 0o600);
      try { writeFileSync(file, text); fsyncSync(file); } finally { closeSync(file); }
      beforeRename();
      renameSync(stage, path);
    },
  };
}

const memoryStorage = (text = null) => ({ text, read() { return this.text; }, write(next) { this.text = next; } });
const identityOf = (worker, device) => ({ member: BigInt(worker.id), team: BigInt(worker.team), device: BigInt(device) });

// Builds a correctly sealed record. Formats 1 and 2 name no member or team.
function outboxRecord(format, state, { device, member, team }, revision, slots) {
  const owner = format === 3n ? { member, team, revision } : {};
  const seal = [format, state, device, ...Object.values(owner), ...slots]
    .reduce((sum, item) => functions["fieldwork.seal.step"](sum, item).value, 1n);
  const head = Object.fromEntries(Object.entries({ format, state, device, ...owner }).map(([key, value]) => [key, String(value)]));
  return JSON.stringify({ ...head, slots: slots.map(String), seal: String(seal) });
}

const observation = (worker, device, item) => ({
  assignment_id: Number(item.assignment), device_id: device, member_id: worker.id, team: worker.team,
  sequence: Number(item.sequence), reading: Number(item.reading), condition: conditions[Number(item.condition)], verdict: "Pending",
});

function transport(worker, device, { loseReplies = 0 } = {}) {
  return {
    async submit(item) {
      const reply = await request("POST", "observation", { cookie: worker.cookie, body: observation(worker, device, item) });
      if (loseReplies > 0) { loseReplies--; return 0; }
      return reply.status;
    },
    async lookup(sequence) {
      const reply = await request("GET", "observation?filter.device_id=" + device, { cookie: worker.cookie });
      const row = reply.status === 200 ? reply.value.find(item => BigInt(item.sequence) === sequence) : undefined;
      return {
        status: reply.status,
        row: row ? { assignment: BigInt(row.assignment_id), reading: BigInt(row.reading), condition: BigInt(conditions.indexOf(row.condition)) } : null,
      };
    },
  };
}
const airplane = { submit: async () => 0, lookup: async () => ({ status: 0, row: null }) };

try {
  const account = { active: true, admin: false, supervisor: false, team: 1, password };
  const first = spawnSync(process.execPath, [join(site, "server.mjs"), "--init-account", "--data", data], {
    input: JSON.stringify({ ...account, email: "admin@example.test", admin: true, team: 0 }), encoding: "utf8", timeout: 10000,
  });
  assert.equal(first.status, 0, first.stderr);
  await start();

  const admin = { cookie: await signIn("admin@example.test") };
  const people = {};
  for (const [name, fields] of Object.entries({
    north: { supervisor: true }, south: { supervisor: true, team: 2 }, ana: {}, ben: {}, cy: { team: 2 },
  })) {
    const row = await expect(201, "POST", "member", { ...admin, body: { ...account, ...fields, email: name + "@example.test" } });
    people[name] = { id: row.id, team: row.team, cookie: await signIn(row.email) };
  }
  const { north, south, ana, ben, cy } = people;
  const create = async (who, entity, body) => (await expect(201, "POST", entity, { ...who, body: { ...body, team: who.team } })).id;
  const pump = await create(north, "assignment", { title: "Inspect pump" });
  const meter = await create(north, "assignment", { title: "Read meter" });
  const tablet = await create(north, "device", { label: "Ana tablet", member_id: ana.id });
  const phone = await create(north, "device", { label: "Ben phone", member_id: ben.id });
  const spare = await create(north, "device", { label: "Ana replacement", member_id: ana.id });
  await expect(403, "POST", "assignment", { ...ana, body: { title: "Self assigned", team: 1 } });
  await expect(400, "POST", "device", { ...north, body: { label: "Wrong team", member_id: cy.id, team: 1 } });

  // Airplane mode, a full queue and an application restart.
  const open = (worker, device, storage = fileStorage(join(root, "device-" + device + ".json")), legacyOwner = null) =>
    openDevice(functions, storage, identityOf(worker, device), legacyOwner);
  const note = (assignment, reading, condition = 1n, team = 1n) => ({ assignment: BigInt(assignment), reading, condition, team });
  let anaDevice = open(ana, tablet);
  assert.equal(anaDevice.capture(note(pump, 1n, 1n, 2n)), "not-allowed");
  for (let i = 0; i < 8; i++) assert.equal(anaDevice.capture(note(i ? meter : pump, BigInt(100 + i))), "stored");
  assert.equal(anaDevice.capture(note(meter, 999n)), "full");
  assert.equal(await anaDevice.sync(airplane), "retry");
  // Model an expired session: no entry may be acknowledged on a 401.
  const expired = { submit: async () => 401, lookup: async () => ({ status: 401, row: null }) };
  assert.equal(await anaDevice.sync(expired), "sign-in");
  assert.equal(anaDevice.pending().length, 8);
  anaDevice = open(ana, tablet);
  const queued = anaDevice.pending();
  assert.deepEqual(queued.map(item => item.reading), [100n, 101n, 102n, 103n, 104n, 105n, 106n, 107n]);

  // The server commits but its reply is lost. Entry 3 arrives early.
  assert.equal(await anaDevice.sync(transport(ana, tablet, { loseReplies: 1 })), "retry");
  assert.equal(await transport(ana, tablet).submit(queued[3]), 201);
  anaDevice = open(ana, tablet);
  assert.equal(anaDevice.pending().length, 8);
  const began = performance.now();
  assert.equal(await anaDevice.sync(transport(ana, tablet)), "synced");
  const syncMs = Math.round(performance.now() - began);
  anaDevice.acknowledge(0n);
  const stored = async () => (await expect(200, "GET", "observation", north)).sort((a, b) => a.id - b.id);
  let rows = await stored();
  assert.deepEqual(rows.map(row => row.sequence).sort(), [0, 1, 2, 3, 4, 5, 6, 7]);

  // A reused sequence with different content stays queued as a conflict.
  const forked = open(ana, tablet, memoryStorage());
  assert.equal(forked.capture(note(pump, 555n)), "stored");
  assert.equal(await forked.sync(transport(ana, tablet)), "conflict");
  assert.equal(forked.pending().length, 1);

  // Two writers. Both observations survive until a supervisor chooses one.
  const benDevice = open(ben, phone);
  assert.equal(benDevice.capture(note(pump, 240n, 2n)), "stored");
  assert.equal(await benDevice.sync(transport(ben, phone)), "synced");
  rows = await stored();
  const anaRow = rows.find(row => row.device_id === tablet && row.sequence === 0);
  const benRow = rows.find(row => row.device_id === phone);
  const state = async () => (await expect(200, "GET", "assignment/" + pump, north)).state;
  assert.equal(await state(), "Conflict: choose one observation");
  const act = (who, status, row, verb, body = {}) => expect(status, "POST", "observation/" + row.id + "/actions/" + verb, { ...who, body });
  await act(ben, 403, benRow, "accept");
  // A correction needs a different, valid reading on a pending row.
  await act(ben, 403, anaRow, "correct", { input_reading: 101 });
  for (const input_reading of [100, -1, 16777216]) await act(north, 400, anaRow, "correct", { input_reading });
  await act(north, 200, anaRow, "accept");
  await act(north, 400, benRow, "accept");
  await act(north, 200, anaRow, "reject");
  await act(north, 200, benRow, "accept");
  assert.equal(await state(), "Settled");
  await act(north, 400, benRow, "correct", { input_reading: 241 });
  assert.deepEqual((await stored()).filter(row => row.assignment_id === pump).map(row => [row.reading, row.verdict]),
    [[100, "Rejected"], [240, "Accepted"]]);

  // Another team sees no rows and cannot write as this team.
  for (const other of [cy, south]) {
    for (const entity of ["observation", "assignment", "device"]) assert.deepEqual(await expect(200, "GET", entity, other), []);
    await expect(404, "GET", "observation/" + anaRow.id, other);
    await expect(404, "GET", "observation/" + anaRow.id + "/history", other);
    await act(other, 404, anaRow, "accept");
    await act(other, 404, anaRow, "correct", { input_reading: 101 });
    const csv = await expect(200, "GET", "observation?format=csv", other);
    assert.equal(csv.trim().split(/\r?\n/).length, 1);
  }
  const forged = observation(ana, tablet, { assignment: pump, sequence: 100, reading: 1, condition: 0 });
  await expect(403, "POST", "observation", { ...cy, body: forged });
  await expect(401, "GET", "observation");

  // Revocation stops sync and keeps the unsent entry on the device.
  const revoke = active => expect(200, "PUT", "member/" + ana.id, { ...north,
    body: { email: "ana@example.test", active, admin: false, supervisor: false, team: 1 } });
  assert.equal(anaDevice.capture(note(meter, 300n)), "stored");
  await revoke(false);
  assert.equal(await anaDevice.sync(transport(ana, tablet)), "sign-in");
  assert.equal((await request("POST", "session", { body: { login: "ana@example.test", password } })).status, 401);
  assert.equal(open(ana, tablet).pending().length, 1);
  await revoke(true);
  ana.cookie = await signIn("ana@example.test");
  assert.equal(await anaDevice.sync(transport(ana, tablet)), "synced");

  // Formats 1 and 2 do not name their owner. An operator must supply the known
  // prior owner. Every refusal and an interrupted upgrade keep the old bytes.
  const path = join(root, "device-" + spare + ".json"), owner = identityOf(ana, spare);
  function recoverLegacy(file, format, item, reading) {
    const legacy = outboxRecord(format, 1n << 31n, owner, 0n, [item, 0n, 0n, 0n, 0n, 0n, 0n, 0n]);
    writeFileSync(file, legacy);
    const attempt = (worker, known, beforeRename) => () => open(worker, spare, fileStorage(file, beforeRename), known);
    for (const [worker, known, error] of [
      [ana, null, /legacy owner/],
      [ben, null, /legacy owner/],
      [ben, owner, /another worker|legacy owner/],
      [ana, identityOf(ben, spare), /another worker|legacy owner/],
      [ana, { ...owner, team: 2n }, /another worker|legacy owner/],
      [ana, identityOf(ana, phone), /another device|legacy owner/],
    ]) {
      assert.throws(attempt(worker, known), error);
      assert.equal(readFileSync(file, "utf8"), legacy);
    }
    assert.throws(attempt(ana, owner, () => { throw new Error("power lost"); }), /power lost/);
    assert.equal(readFileSync(file, "utf8"), legacy);
    const recovered = attempt(ana, owner)();
    const queue = device => device.pending().map(row => [row.assignment, row.reading, row.condition]);
    assert.deepEqual(queue(recovered), [[BigInt(meter), reading, 0n]]);
    const record = JSON.parse(readFileSync(file, "utf8"));
    assert.deepEqual([record.format, record.device, record.member, record.team, record.revision],
      ["3", String(spare), String(ana.id), String(ana.team), "1"]);
    // The owner is now part of the record, so no further recovery is needed.
    assert.deepEqual(queue(attempt(ana, null)()), queue(recovered));
    return recovered;
  }
  recoverLegacy(join(root, "legacy-format-2.json"), 2n, functions["fieldwork.entry.pack"](BigInt(meter), 78n, 0n).value, 78n);
  // The replacement device resumes its recovered format 1 queue.
  const upgraded = recoverLegacy(path, 1n, (BigInt(meter) << 24n) + 77n, 77n);
  assert.equal(await upgraded.sync(transport(ana, spare)), "synced");

  // Damaged or foreign records are refused and left for recovery.
  const good = readFileSync(path, "utf8");
  const damaged = good.replace(/"state":"\d+"/, '"state":"2147483648"');
  assert.notEqual(damaged, good);
  writeFileSync(path, damaged);
  assert.throws(() => open(ana, spare), /seal mismatch/);
  assert.equal(readFileSync(path, "utf8"), damaged);
  writeFileSync(path, good);
  assert.throws(() => open(ben, phone, fileStorage(path)), /another device/);

  // The reply to entry 1 is lost and its row is corrected on the server before
  // the device reconnects. Neither version may replace the other, and the
  // entry queued behind the conflict must still get through.
  const link = transport(ana, spare);
  let stale = open(ana, spare);
  for (const reading of [80n, 81n]) assert.equal(stale.capture(note(meter, reading)), "stored");
  assert.equal(await stale.sync(transport(ana, spare, { loseReplies: 1 })), "retry");
  const spareRows = async () => (await stored()).filter(row => row.device_id === spare);
  const sent = (await spareRows()).find(row => row.sequence === 1);
  assert.equal(sent.reading, 80);
  await expect(200, "PUT", "observation/" + sent.id, { ...ana,
    body: observation(ana, spare, { assignment: meter, sequence: 1, reading: 85, condition: 1 }) });
  stale = open(ana, spare);
  assert.equal(await stale.sync(link), "conflict");
  const waiting = device => device.pending().map(item => [item.sequence, item.reading]);
  const blocked = [[1n, 80n], [2n, 81n]];
  // Offline, signed out or interrupted, the choice leaves the record alone.
  const before = readFileSync(path, "utf8");
  assert.equal(await stale.keepBoth(1n, airplane), "retry");
  assert.equal(await stale.keepBoth(1n, expired), "sign-in");
  await assert.rejects(open(ana, spare, fileStorage(path, () => { throw new Error("power lost"); })).keepBoth(1n, link), /power lost/);
  assert.equal(readFileSync(path, "utf8"), before);
  assert.deepEqual(waiting(stale), blocked);
  // An entry behind the conflict cannot be moved, and a repeated choice is stale.
  assert.equal(await stale.keepBoth(2n, link), "stale");
  assert.equal(await stale.keepBoth(1n, link), "kept");
  assert.equal(await stale.keepBoth(1n, link), "stale");
  stale = open(ana, spare);
  assert.deepEqual(waiting(stale), [[2n, 81n], [3n, 80n]]);
  assert.equal(await stale.sync(link), "synced");
  assert.deepEqual((await spareRows()).map(row => [row.sequence, row.reading]).sort((a, b) => a[0] - b[0]),
    [[0, 77], [1, 85], [2, 81], [3, 80]]);

  // A transport exception is a retry, preserving the queue bytes.
  const disconnected = { submit: async () => { throw new Error("offline"); },
    lookup: async () => { throw new Error("offline"); } };
  const memory = { text: null, read() { return this.text; }, write(text) { this.text = text; } };
  const concurrent = open(ana, spare, memory);
  assert.equal(concurrent.capture(note(meter, 90n)), "stored");
  const saved = memory.text;
  assert.equal(await concurrent.sync(disconnected), "retry");
  assert.equal(await concurrent.keepBoth(0n, disconnected), "retry");
  assert.equal(memory.text, saved);

  // Only a 200 lookup with a matching row acknowledges. Any other status,
  // including another success code, leaves the queue and its bytes alone.
  for (const recover of ["sync", "keepBoth"]) {
    const store = memoryStorage(), device = open(ana, spare, store);
    assert.equal(device.capture(note(meter, 94n)), "stored");
    const kept = store.text, queue = device.pending();
    const match = { assignment: BigInt(meter), reading: 94n, condition: 1n };
    // A 400 submission means the sequence may be taken, so sync looks it up.
    const answering = (status, row) => ({ submit: async () => 400, lookup: async () => ({ status, row }) });
    const unchanged = async (expected, link, label) => {
      for (const operation of ["sync", "keepBoth"]) {
        const result = operation === "sync" ? await device.sync(link) : await device.keepBoth(0n, link);
        assert.equal(result, expected, operation + " " + label);
        assert.equal(store.text, kept, operation + " " + label);
        assert.deepEqual(device.pending(), queue, operation + " " + label);
      }
    };
    for (const [status, expected] of [[201, "review"], [202, "review"], [204, "review"], [400, "review"], [403, "review"],
      [401, "sign-in"], [0, "retry"], [409, "retry"], [429, "retry"], [503, "retry"]]) {
      for (const row of [match, { ...match, reading: 95n }, null]) await unchanged(expected, answering(status, row), "lookup " + status);
    }
    await unchanged("review", answering(200, null), "missing row");
    await unchanged("retry", { submit: async () => 400, lookup: async () => { throw new Error("interrupted"); } }, "interrupted lookup");
    // The same entry is acknowledged once a completed lookup finds its row.
    const found = answering(200, match);
    if (recover === "sync") assert.equal(await device.sync(found), "synced");
    else assert.equal(await device.keepBoth(0n, found), "acknowledged");
    assert.deepEqual(open(ana, spare, store).pending(), []);
  }

  let release;
  const delayed = { lookup: () => new Promise(resolve => { release = resolve; }) };
  const choice = concurrent.keepBoth(0n, delayed);
  assert.equal(await concurrent.sync({ submit: async () => 201 }), "synced");
  release({ status: 200, row: { assignment: BigInt(meter), reading: 91n, condition: 1n } });
  assert.equal(await choice, "stale");
  assert.deepEqual(concurrent.pending(), []);

  // At the last sequence, a conflict remains intact when no new number exists.
  const last = 1073741823n, endState = (1073741824n << 31n) + last;
  const words = Array(8).fill(0n);
  words[Number(last % 8n)] = functions["fieldwork.entry.pack"](BigInt(meter), 92n, 1n).value;
  const finalRecord = outboxRecord(3n, endState, owner, 1n, words);
  const finalStore = memoryStorage(finalRecord);
  const finalDevice = open(ana, spare, finalStore);
  const conflicting = { lookup: async () => ({ status: 200, row: { assignment: BigInt(meter), reading: 93n, condition: 1n } }) };
  assert.equal(await finalDevice.keepBoth(last, conflicting), "exhausted");
  assert.equal(finalStore.text, finalRecord);
  assert.deepEqual(finalDevice.pending().map(item => item.reading), [92n]);

  const readings = device => device.pending().map(item => item.reading);
  // A queue stays with the member, team and device that wrote it, even after
  // the device is reassigned. A supplied legacy owner cannot override that.
  {
    const store = memoryStorage(), device = open(ana, spare, store);
    for (const [reading, revision] of [[110n, "1"], [111n, "2"]]) {
      assert.equal(device.capture(note(meter, reading)), "stored");
      const record = JSON.parse(store.text);
      assert.deepEqual([record.format, record.device, record.member, record.team, record.revision],
        ["3", String(spare), String(ana.id), String(ana.team), revision]);
    }
    const owned = store.text;
    for (const [worker, target, known, error] of [
      [ben, spare, null, /another worker/],
      [ben, spare, owner, /another worker/],
      [{ ...ana, team: 2 }, spare, null, /another worker/],
      [ana, tablet, null, /another device/],
    ]) {
      assert.throws(() => open(worker, target, store, known), error);
      assert.equal(store.text, owned);
    }
    // Editing the owner without resealing is damage, not a reassignment.
    const edited = JSON.stringify({ ...JSON.parse(owned), member: String(ben.id) });
    const editedStore = memoryStorage(edited);
    assert.throws(() => open(ben, spare, editedStore), /seal mismatch/);
    assert.equal(editedStore.text, edited);
    assert.deepEqual(readings(open(ana, spare, store)), [110n, 111n]);
  }

  // Two handles share one record. A handle that waited on the network must not
  // overwrite a reading the other handle captured in the meantime.
  {
    const store = memoryStorage(), slow = open(ana, spare, store);
    assert.equal(slow.capture(note(meter, 120n)), "stored");
    const rival = open(ana, spare, store);
    let answer;
    const lateChoice = slow.keepBoth(0n, { lookup: () => new Promise(resolve => { answer = resolve; }) });
    assert.equal(rival.capture(note(meter, 121n)), "stored");
    let won = store.text;
    answer({ status: 200, row: { assignment: BigInt(meter), reading: 129n, condition: 1n } });
    await assert.rejects(lateChoice, /stale outbox/);
    assert.equal(store.text, won);
    assert.throws(() => slow.capture(note(meter, 122n)), /stale outbox/);
    assert.equal(store.text, won);

    // The same holds when the delayed reply is an acknowledgement.
    const syncing = open(ana, spare, store);
    const lateSync = syncing.sync({ submit: () => new Promise(resolve => { answer = resolve; }) });
    assert.equal(rival.capture(note(meter, 123n)), "stored");
    won = store.text;
    answer(201);
    await assert.rejects(lateSync, /stale outbox/);
    assert.equal(store.text, won);

    const reopened = open(ana, spare, store), submitted = [];
    assert.deepEqual(readings(reopened), [120n, 121n, 123n]);
    assert.equal(await reopened.sync({ submit: async item => { submitted.push(item.reading); return 201; } }), "synced");
    assert.deepEqual(submitted, [120n, 121n, 123n]);
    assert.deepEqual(readings(open(ana, spare, store)), []);
  }

  // Revisions are bounded. At the limit the queue stays readable but unchanged.
  for (const [revision, admitted] of [[0n, false], [1n, true], [2147483647n, true], [2147483648n, false]]) {
    const sealed = outboxRecord(3n, endState, owner, revision, words), store = memoryStorage(sealed);
    if (admitted) assert.deepEqual(readings(open(ana, spare, store)), [92n]);
    else assert.throws(() => open(ana, spare, store));
    assert.equal(store.text, sealed);
  }
  const spentRecord = outboxRecord(3n, 0n, owner, 2147483647n, Array(8).fill(0n)), spentStore = memoryStorage(spentRecord);
  const spent = open(ana, spare, spentStore);
  assert.throws(() => spent.capture(note(meter, 130n)));
  assert.equal(spentStore.text, spentRecord);
  assert.deepEqual(spent.pending(), []);

  // The generated module makes these decisions, not the host.
  for (const [expected, ...args] of [
    [0n, 3n, 1n, 7n, 5n, 1n, 7n, 5n, 1n],
    [1n, 1n, 0n, 7n, 5n, 1n, 7n, 5n, 1n],
    [1n, 2n, 0n, 7n, 5n, 1n, 7n, 5n, 1n],
    [2n, 4n, 1n, 7n, 5n, 1n, 7n, 5n, 1n],
    [2n, 3n, 0n, 7n, 5n, 1n, 7n, 5n, 1n],
    [2n, 3n, 2147483648n, 7n, 5n, 1n, 7n, 5n, 1n],
    [2n, 3n, 1n, 7n, 5n, 1n, 7n, 0n, 1n],
    [3n, 3n, 1n, 8n, 5n, 1n, 7n, 5n, 1n],
    [4n, 3n, 1n, 7n, 6n, 1n, 7n, 5n, 1n],
    [4n, 3n, 1n, 7n, 5n, 2n, 7n, 5n, 1n],
    [5n, 2n, 0n, 7n, 0n, 0n, 7n, 5n, 1n],
  ]) assert.equal(functions["fieldwork.outbox.admit"](...args).value, expected, "admit " + args.join(", "));
  for (const [expected, ...args] of [
    [1n, 0n, true], [2n, 1n, true], [2147483647n, 2147483646n, true],
    [-1n, 2147483647n, true], [-1n, 1n, false], [-1n, -1n, true],
  ]) assert.equal(functions["fieldwork.outbox.advance"](...args).value, expected, "advance " + args.join(", "));
  // Each operation has its own status table. 201 is a success only for a submission.
  for (const [status, reply, reconcile, preflight] of [
    [0n, 4n, 4n, 0n], [200n, 3n, 0n, 200n], [201n, 0n, 3n, 422n], [204n, 3n, 3n, 422n], [302n, 3n, 3n, 422n],
    [400n, 1n, 3n, 422n], [401n, 2n, 2n, 401n], [403n, 3n, 3n, 422n], [409n, 4n, 4n, 409n], [422n, 3n, 3n, 422n],
    [429n, 4n, 4n, 429n], [499n, 3n, 3n, 422n], [500n, 4n, 4n, 500n], [599n, 4n, 4n, 599n],
  ]) {
    assert.equal(functions["fieldwork.sync.reply"](status).value, reply, "reply " + status);
    assert.equal(functions["fieldwork.sync.preflight"](status).value, preflight, "preflight " + status);
    for (const [found, same, expected] of [[true, true, reconcile], [true, false, status === 200n ? 5n : reconcile],
      [false, false, status === 200n ? 3n : reconcile]]) {
      assert.equal(functions["fieldwork.sync.reconcile"](status, found, same).value, expected, "reconcile " + [status, found, same].join(", "));
    }
  }

  for (const [expected, ...args] of [
    [6n, 400n, 200n, false, false], [5n, 400n, 200n, true, false], [0n, 400n, 200n, true, true], [4n, 400n, 0n, false, false],
    [2n, 400n, 401n, false, false], [3n, 400n, 404n, false, false], [3n, 0n, 200n, false, false], [3n, 403n, 200n, false, false],
  ]) assert.equal(functions["fieldwork.sync.recover"](...args).value, expected, "recover " + args.join(", "));
  const sample = functions["fieldwork.entry.pack"](7n, 42n, 2n).value;
  refused("fieldwork.entry.reassign", sample, 8n, 3n);
  refused("fieldwork.entry.reassign", sample, 0n, 6n);
  refused("fieldwork.entry.field", sample, 3n);
  refused("fieldwork.outbox.requeue", 1n << 31n, 0n, 6n);
  refused("fieldwork.outbox.requeue", 1n << 31n, 0n, 3n);
  refused("fieldwork.outbox.capture", 8n << 31n);
  refused("fieldwork.outbox.acknowledge", 1n << 31n, 1n);
  refused("fieldwork.entry.pack", 1n, 16777216n, 0n);
  refused("fieldwork.entry.upgrade", 5n);

  // Acknowledged observations survive a server restart.
  rows = await stored();
  assert.equal(rows.length, 14);
  await stop();
  await start();
  assert.deepEqual(await stored(), rows);

  await assignmentWorkload({ functions, root, fileStorage, request, expect, create, open, signIn, transport, revoke,
    address: () => server.base, stop, start, people, pump, meter });
  console.log(JSON.stringify({ status: "passed", observations: rows.length, loopbackSyncMs: syncMs, entriesSynced: 8, offlineAssignments: "passed", refusedEntryRecovery: "passed" }));
} finally {
  await stop();
  rmSync(root, { recursive: true, force: true });
}
