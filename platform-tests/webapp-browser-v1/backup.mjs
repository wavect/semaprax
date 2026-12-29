// node backup.mjs /path/to/generated/workboard (Node.js 22+)
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { once } from "node:events";
import { existsSync, linkSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const script = resolve(process.argv[2], "server.mjs");
const root = mkdtempSync(join(tmpdir(), "semaprax-backup-"));
const data = join(root, "live"), backup = join(root, "copy");
const restored = join(root, "restored"), receipt = join(root, "trusted.sha256");
const digest = bytes => createHash("sha256").update(bytes).digest("hex");
const email = "worker@example.test", password = randomBytes(24).toString("hex");
const task = { title: "Work", points: 7, stage: "Open", review: "Open" };
const read = (dir, file = "state.json") => readFileSync(join(dir, file), "utf8");
const checkSecret = text => assert.ok(!text.includes(password), "plaintext password leaked");

function run(dir, flags, success, input = "") {
  return offline(["--data", dir, ...flags], success, input);
}
function offline(flags, success, input = "") {
  const result = spawnSync(process.execPath, [script, ...flags], { cwd: root, input, encoding: "utf8", timeout: 10000 });
  assert.ifError(result.error);
  assert.equal(result.signal, null);
  checkSecret(result.stdout + result.stderr);
  const output = result.stdout + result.stderr;
  assert.ok(!output.includes("listening on") && !output.includes(email) && !output.includes(root));
  assert.ok(!/[0-9a-f]{32}:[0-9a-f]{64}/.test(output), "password hash leaked");
  assert.equal(result.status === 0, success, "unexpected offline exit " + result.status);
  if (!success) {
    assert.equal(result.stdout, "");
    assert.ok(!/[0-9a-f]{64}/i.test(output), "digest or token leaked on refusal");
  }
  return result.stdout;
}
function refuse(dir, dest, ...flags) {
  const exists = existsSync(dest);
  run(dir, ["--backup-to", dest, ...flags], false);
  assert.equal(existsSync(dest), exists);
}

async function serve(dir, check, flags = []) {
  const child = spawn(process.execPath, [script, "--data", dir, "--port", "0", ...flags],
    { stdio: ["ignore", "pipe", "pipe", "ipc"] });
  const closed = once(child, "close");
  let output = "";
  try {
    const base = await new Promise((ok, fail) => {
      const timer = setTimeout(() => fail(new Error("server startup timed out")), 10000);
      child.once("error", fail);
      child.once("exit", () => { clearTimeout(timer); fail(new Error("server exited before startup")); });
      child.stderr.on("data", chunk => { output += chunk; });
      child.stdout.on("data", chunk => {
        output += chunk;
        const match = /listening on (http:\/\/127\.0\.0\.1:\d+)\//.exec(output);
        if (match) { clearTimeout(timer); ok(match[1] + "/api/"); }
      });
    });
    await check(base);
  } finally {
    if (child.connected) child.send("semaprax.webapp.stop.v1");
    const timer = setTimeout(() => child.kill("SIGKILL"), 5000);
    try { assert.deepEqual(await closed, [0, null]); } finally { clearTimeout(timer); }
    checkSecret(output);
  }
}

async function request(base, path, status, cookie = "", method = "GET", body) {
  const headers = { cookie };
  if (method !== "GET") {
    const seed = await request(base, "session/csrf", 200, cookie);
    headers.cookie = [cookie, seed.cookie].filter(Boolean).join("; ");
    headers["x-csrf-token"] = seed.value.token;
    headers["content-type"] = "application/json";
  }
  const res = await fetch(base + path, {
    method, headers, body: JSON.stringify(body), redirect: "error", signal: AbortSignal.timeout(10000),
  });
  const text = await res.text();
  checkSecret(text);
  assert.equal(res.status, status, method + " " + path + " returned " + res.status);
  return { value: text && JSON.parse(text), cookie: res.headers.get("set-cookie")?.split(";")[0] };
}
async function login(base) {
  const { cookie } = await request(base, "session", 200, "", "POST", { login: email, password });
  assert.match(cookie, /^sid=[0-9a-f]{64}$/);
  return cookie;
}

function saveBackup(destination) {
  const stdout = run(data, ["--backup-to", destination], true);
  const hash = digest(readFileSync(join(destination, "state.json")));
  assert.equal(stdout, "backup complete; restored users must sign in again\nsha256=" + hash + "\n");
  return hash;
}

function checkPrivateCopy(path) {
  assert.deepEqual(readdirSync(path), ["state.json"]);
  const dir = lstatSync(path), file = lstatSync(join(path, "state.json"));
  assert.ok(dir.isDirectory() && file.isFile());
  if (process.platform !== "win32") {
    assert.equal(dir.mode & 0o777, 0o700);
    assert.equal(file.mode & 0o777, 0o600);
    assert.equal(file.nlink, 1);
  }
}
function checkCopy(state) {
  checkPrivateCopy(backup);
  const copy = JSON.parse(read(backup));
  const auth = JSON.parse(state.auth);
  assert.equal(Object.keys(auth.sessions).length, 1);
  assert.deepEqual(JSON.parse(copy.auth), { ...auth, sessions: {} });
  assert.equal(copy.version, state.version);
  assert.equal(copy.db, state.db);
  assert.equal(copy.audit, state.audit);
}

function checkRefusals(state) {
  const rejected = join(root, "rejected"), existing = join(root, "existing");
  mkdirSync(existing);
  refuse(data, existing);
  assert.deepEqual(readdirSync(existing), []);
  refuse(data, join(data, "inside"));
  if (process.platform !== "win32") {
    const alias = join(root, "alias");
    symlinkSync(data, alias, "dir");
    refuse(data, join(alias, "inside"));
  }
  for (const flags of [["--setup"], ["--migrate"], ["--init-account"], ["--port", "0"], ["--host", "127.0.0.1"], ["--self-test"]]) {
    refuse(data, rejected, ...flags);
  }

  const bad = join(root, "invalid");
  refuse(bad, rejected);
  assert.ok(!existsSync(bad));
  mkdirSync(bad);
  // Even valid mirrors cannot stand in for the committed snapshot.
  for (const [file, value] of [["db.json", state.db], ["auth.json", state.auth], ["audit.jsonl", state.audit]]) {
    writeFileSync(join(bad, file), value);
  }
  refuse(bad, rejected);
  const schema = JSON.parse(state.db), invalid = JSON.parse(state.db);
  schema.schema.entities.pop();
  invalid.rows.task[0].points = "-1";
  const auth = JSON.parse(state.auth), stale = JSON.parse(state.db);
  auth.passwords["1"] = "invalid";
  stale.next.task = "1";
  for (const bytes of [
    "{", JSON.stringify({ ...state, version: 99 }),
    JSON.stringify({ ...state, db: JSON.stringify(schema) }),
    JSON.stringify({ ...state, db: JSON.stringify(invalid) }),
    JSON.stringify({ ...state, db: JSON.stringify(stale) + "\n" }),
    JSON.stringify({ ...state, auth: JSON.stringify(auth) + "\n" }),
    JSON.stringify({ ...state, auth: "{" }),
    JSON.stringify({ ...state, audit: state.audit.trimEnd() }),
    JSON.stringify({ ...state, audit: "not json\n" }),
  ]) {
    writeFileSync(join(bad, "state.json"), bytes);
    refuse(bad, rejected);
    assert.equal(read(bad), bytes);
  }
}

function checkRecoveryHistory() {
  // Start with an accepted, session-free backup. Change one invariant at a time
  // and supply the matching receipt, so restore has to inspect the contents.
  const source = join(root, "history"), dest = join(root, "history-rejected");
  mkdirSync(source);
  const state = JSON.parse(read(backup));
  const events = state.audit.trimEnd().split("\n").map(line => JSON.parse(line));
  const [created] = events;
  assert.equal(created.entity, "member");
  assert.deepEqual(created.changes.password, [null, "changed"]);
  const auth = JSON.parse(state.auth);
  assert.ok(Object.hasOwn(auth.passwords, String(created.id)));
  delete auth.passwords[created.id];
  const withEvent = patch => ({
    ...state, audit: [{ ...created, ...patch }, ...events.slice(1)].map(event => JSON.stringify(event) + "\n").join(""),
  });
  const withChanges = patch => withEvent({ changes: { ...created.changes, ...patch } });
  for (const candidate of [
    { ...state, auth: JSON.stringify(auth) + "\n" },
    withEvent({ at: "2025-02-30T12:00:00.000Z" }),
    withEvent({ by: "1" }),
    withEvent({ id: { source: "1" } }),
    { ...state, audit: state.audit.replace('"by":null', '"by":9223372036854775808') },
    { ...state, audit: state.audit.replace('"password":', '"password":[null,"hidden"],"password":') },
    withEvent({ id: String(created.id) }),
    withEvent({ seq: String(created.seq) }),
    withChanges({ password: [null, password] }),
    withChanges({ password: ["old", "changed"] }),
    withChanges({ email: [null] }),
    withChanges({ email: [null, { value: email }] }),
  ]) {
    const bytes = JSON.stringify(candidate) + "\n";
    writeFileSync(join(source, "state.json"), bytes);
    refuse(source, dest);
    offline(["--restore-from", source, "--expect-sha256", digest(bytes), "--data", dest], false);
    assert.ok(!existsSync(dest));
    assert.deepEqual(readdirSync(source), ["state.json"]);
    assert.ok(read(source) === bytes, "refusal modified the source");
  }
}

async function checkPasswordlessHistory() {
  const source = join(root, "setup"), copy = join(root, "setup-copy"), target = join(root, "setup-restored");
  await serve(source, async base => {
    await request(base, "member", 201, "", "POST", { email, active: true, viewer: false });
  }, ["--setup"]);
  // A field retired by a migration remains valid in the audit trail.
  const state = JSON.parse(read(source)), event = JSON.parse(state.audit);
  assert.deepEqual(JSON.parse(state.auth).passwords, {});
  assert.equal(event.by, null);
  assert.ok(!Object.hasOwn(event.changes, "password"));
  event.changes.former_label = [null, "Before migration"];
  // An old actor need not still exist. Keep the exact integer token.
  state.audit = JSON.stringify(event).replace('"by":null', '"by":9223372036854775807') + "\n";
  const bytes = JSON.stringify(state) + "\n";
  writeFileSync(join(source, "state.json"), bytes);
  run(source, ["--backup-to", copy], true);
  assert.equal(read(copy), bytes);
  offline(["--restore-from", copy, "--expect-sha256", digest(bytes), "--data", target], true);
  assert.equal(read(target), bytes);
}

function checkRestore(later) {
  const hash = readFileSync(receipt, "utf8"), bytes = read(backup);
  assert.equal(hash, digest(bytes));
  const args = (source = backup, dir = restored, expected = hash) =>
    ["--restore-from", source, "--expect-sha256", expected, "--data", dir];
  const refuseRestore = flags => {
    const before = readdirSync(root).sort();
    offline(flags, false);
    assert.deepEqual(readdirSync(root).sort(), before);
    assert.deepEqual(readdirSync(backup), ["state.json"]);
    assert.equal(read(backup), bytes);
    assert.equal(readFileSync(receipt, "utf8"), hash);
  };
  const existing = join(root, "existing");
  refuseRestore(args(backup, existing));
  assert.deepEqual(readdirSync(existing), []);
  refuseRestore(args(backup, join(backup, "nested")));
  refuseRestore(args(backup, join(root, "missing-parent", "new")));
  refuseRestore(args(join(root, "missing-backup")));
  // The newer export is also valid, but the separately kept receipt binds only the first.
  const laterHash = digest(read(later));
  assert.notEqual(laterHash, hash);
  refuseRestore(args(later));
  assert.equal(digest(read(later)), laterHash);
  for (const extra of [["--setup"], ["--migrate"], ["--init-account"], ["--self-test"],
    ["--port", "0"], ["--host", "127.0.0.1"], ["--backup-to", join(root, "other")],
    ["--expect-sha256", hash], ["--restore-from", backup], ["--data", restored]]) {
    refuseRestore([...args(), ...extra]);
  }
  refuseRestore(["--restore-from", backup, "--data", restored]);
  refuseRestore(["--expect-sha256", hash, "--data", restored]);
  refuseRestore(["--restore-from", backup, "--expect-sha256", hash]);
  for (const invalid of [hash.slice(1), hash + "0", hash.toUpperCase(), "z".repeat(64)]) {
    refuseRestore(args(backup, restored, invalid));
  }

  const bad = join(root, "candidate"), file = join(bad, "state.json");
  mkdirSync(bad);
  const state = JSON.parse(bytes), invalid = JSON.parse(state.db);
  invalid.rows.task[0].points = "-1";
  // A matching digest does not authorize migration, repair, or session stripping.
  for (const candidate of [
    "{", bytes + " ", read(data), JSON.stringify({ ...state, version: 99 }) + "\n",
    JSON.stringify({ ...state, db: JSON.stringify(invalid) + "\n" }) + "\n",
    JSON.stringify({ ...state, audit: state.audit.trimEnd() }) + "\n",
    JSON.stringify({ ...state, extra: true }) + "\n",
  ]) {
    writeFileSync(file, candidate);
    refuseRestore(args(bad, restored, digest(candidate)));
    assert.equal(read(bad), candidate);
  }
  writeFileSync(file, bytes);
  writeFileSync(join(bad, ".extra"), "keep");
  refuseRestore(args(bad));
  assert.equal(read(bad, ".extra"), "keep");
  rmSync(join(bad, ".extra"));
  if (process.platform !== "win32") {
    const alias = join(root, "linked-backup");
    symlinkSync(backup, alias, "dir");
    refuseRestore(args(alias));
    const duplicate = join(root, "hard-linked-state");
    linkSync(file, duplicate);
    refuseRestore(args(bad));
    assert.equal(readFileSync(duplicate, "utf8"), bytes);
    assert.equal(lstatSync(file).nlink, 2);
    rmSync(duplicate);
    rmSync(file);
    symlinkSync(join(backup, "state.json"), file);
    refuseRestore(args(bad));
    assert.ok(lstatSync(file).isSymbolicLink());
  }

  offline(args(), true);
  checkPrivateCopy(restored);
  assert.equal(read(restored), bytes);
  refuseRestore(args());
  assert.equal(read(restored), bytes);
}

try {
  run(data, ["--init-account"], true, JSON.stringify({ email, active: true, viewer: false, password }));
  let original, first, history;
  await serve(data, async base => {
    original = await login(base);
    first = (await request(base, "task", 201, original, "POST", task)).value;
    // Leave a gap so recomputing next from the surviving rows would reuse ID 2.
    await request(base, "task", 201, original, "POST", { ...task, title: "Discard" });
    await request(base, "task/2", 204, original, "DELETE");
    history = (await request(base, "audit", 200, original)).value;
    assert.equal(history.length, 4);
    const bytes = read(data), state = JSON.parse(bytes);
    const lock = join(".writer-lock", "owner.json"), owner = read(data, lock);
    const mirrors = ["db.json", "auth.json", "audit.jsonl"];
    for (const file of mirrors) writeFileSync(join(data, file), "stale");
    writeFileSync(receipt, saveBackup(backup), { mode: 0o600, flag: "wx" });
    checkCopy(state);
    checkRefusals(state);
    assert.equal(read(data), bytes);
    assert.equal(read(data, lock), owner);
    for (const file of mirrors) assert.equal(read(data, file), "stale");

    const update = await request(base, "task/1", 200, original, "PUT", { ...task, points: 12 });
    assert.equal(update.value.points, 12);
    refuse(data, backup);
    checkCopy(state);
  });

  const live = read(data), later = join(root, "later");
  saveBackup(later);
  checkRecoveryHistory();
  await checkPasswordlessHistory();
  checkRestore(later);
  assert.equal(read(data), live);
  await serve(restored, async base => {
    await request(base, "session", 401, original);
    const fresh = await login(base);
    assert.deepEqual((await request(base, "task/1", 200, fresh)).value, first);
    assert.deepEqual((await request(base, "audit", 200, fresh)).value, history);
    const next = await request(base, "task", 201, fresh, "POST", { ...task, title: "Restored" });
    assert.equal(next.value.id, 3);
    const audit = (await request(base, "audit", 200, fresh)).value;
    assert.equal(audit.at(-1).seq, history.at(-1).seq + 1);
  });
  checkPrivateCopy(backup);
  assert.equal(digest(read(backup)), readFileSync(receipt, "utf8"));
  assert.equal(read(data), live);
  console.log("Workboard live backup, refusal cases, restored sessions, rows, audit and IDs passed");
} finally {
  rmSync(root, { recursive: true, force: true });
}
