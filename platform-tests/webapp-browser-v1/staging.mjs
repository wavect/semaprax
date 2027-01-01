// node staging.mjs /path/to/generated/workboard (Node.js 22+)
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync, statSync, unlinkSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { start, stop } from "./tests/fixture.mjs";

const root = resolve(process.argv[2]);
let fixture = await start(root, undefined, { restartable: true });
const dir = fixture.dataDir;
const files = ["db.json", "auth.json", "audit.jsonl", "state.json"];
const read = file => readFileSync(join(dir, file), "utf8");
const published = () => files.map(read);
const stages = () => readdirSync(dir).filter(name => name.endsWith(".tmp")).sort();

function privateFiles() {
  if (process.platform === "win32") return;
  for (const file of files) assert.equal(statSync(join(dir, file)).mode & 0o777, 0o600, file);
}

function sentinel(name) {
  const path = join(dir, name);
  const bytes = "operator-owned " + name + "\n";
  writeFileSync(path, bytes, { flag: "wx", mode: 0o600 });
  const inode = statSync(path).ino;
  return () => {
    assert.equal(statSync(path).ino, inode);
    assert.equal(read(name), bytes);
    unlinkSync(path);
  };
}

let session;
async function call(path, status, options = {}) {
  const res = await fetch(new URL("api/" + path, fixture.baseURL), {
    ...options, headers: { ...(session && { cookie: session }), ...options.headers },
    redirect: "error", signal: AbortSignal.timeout(10000),
  });
  const text = await res.text();
  assert.equal(res.status, status, path + " " + text);
  return { text, cookie: res.headers.get("set-cookie")?.split(";")[0] };
}

async function write(path, method, data, status) {
  const csrf = await call("session/csrf", 200);
  const headers = { cookie: [session, csrf.cookie].filter(Boolean).join("; "), "x-csrf-token": JSON.parse(csrf.text).token, "content-type": "application/json" };
  return call(path, status, { method, headers, body: JSON.stringify(data) });
}

function save(method, points, status) {
  return write(method === "POST" ? "task" : "task/1", method,
    { title: "Estimate", points, stage: "Open", review: "Open" }, status);
}

async function view() {
  return [(await call("task/1", 200)).text, (await call("task/1/history", 200)).text];
}

try {
  const email = "operator@example.test", password = "workboard-storage-test";
  await write("member", "POST", { email, password, active: true, viewer: false }, 201);
  session = (await write("session", "POST", { login: email, password }, 200)).cookie;
  assert.ok(session);
  await save("POST", 1, 201);
  privateFiles();
  const before = published(), original = await view();
  // A collision during mirror staging must leave even a later, untouched
  // stage intact. Then collide at the last stage after all mirrors staged.
  const removeAudit = sentinel("audit.jsonl.tmp");
  const removeState = sentinel("state.json.tmp");
  for (const remove of [removeAudit, removeState]) {
    const failed = await save("PUT", 2, 500);
    assert.deepEqual(JSON.parse(failed.text), { error: "could not persist" });
    assert.deepEqual(stages(), remove === removeAudit ? ["audit.jsonl.tmp", "state.json.tmp"] : ["state.json.tmp"]);
    assert.deepEqual(published(), before);
    assert.deepEqual(await view(), original);
    await call("~ready", 503);
    remove();
  }
  await save("PUT", 2, 200);
  await call("~ready", 204);
  assert.deepEqual(stages(), []);
  privateFiles();
  const saved = await view(), committed = published();
  assert.equal(JSON.parse(saved[0]).points, 2);
  assert.deepEqual(JSON.parse(saved[1]).map(e => [e.seq, e.action]), [[2, "create"], [3, "update"]]);

  // Make every mirror observably stale. No repair may begin before all
  // four stage names have been checked, including the snapshot's own stage.
  await stop({ server: fixture.server });
  assert.equal(fixture.server.exitCode, 0);
  for (const file of files.slice(0, 3)) writeFileSync(join(dir, file), "stale " + file);
  const stale = published();
  for (const file of files) {
    const stage = file + ".tmp";
    const remove = sentinel(stage);
    const child = spawnSync(process.execPath, [join(root, "server.mjs"), "--data", dir,
      "--host", "127.0.0.1", "--port", "0", "--setup"], { timeout: 5000, encoding: "utf8" });
    assert.ifError(child.error);
    assert.equal(child.status, 1, child.stderr);
    assert.match(child.stderr, /unfinished storage stage/);
    assert.doesNotMatch(child.stdout, /listening on/);
    assert.equal(existsSync(join(dir, ".writer-lock")), false);
    assert.deepEqual(published(), stale);
    assert.deepEqual(stages(), [stage]);
    remove();
  }
  fixture = await fixture.restart();
  await call("~ready", 204);
  assert.deepEqual(await view(), saved);
  assert.deepEqual(published(), committed);
  assert.deepEqual(stages(), []);
  privateFiles();
  console.log("Workboard stage ownership, rollback, private files and startup repair passed");
} finally { await stop(fixture); }
