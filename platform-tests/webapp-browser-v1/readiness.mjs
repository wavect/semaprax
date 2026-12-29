// node readiness.mjs /path/to/generated/workboard (Node.js 22+)
import assert from "node:assert/strict";
import { existsSync, mkdirSync, readdirSync, readFileSync, rmdirSync } from "node:fs";
import { join, resolve } from "node:path";
import { start, stop } from "./tests/fixture.mjs";

const root = resolve(process.argv[2]);
const account = { email: "worker@example.test", password: "workboard-local", active: true, viewer: false };
const credentials = { login: account.email, password: account.password };
const read = (fixture, name) => readFileSync(join(fixture.dataDir, name), "utf8");
const snapshot = fixture => read(fixture, "state.json");

async function call(fixture, path, status, options = {}) {
  const res = await fetch(new URL("api/" + path, fixture.baseURL), {
    ...options, redirect: "error", signal: AbortSignal.timeout(10000),
  });
  const text = await res.text();
  assert.equal(res.status, status, (options.method ?? "GET") + " " + path + " " + text);
  return { headers: res.headers, text };
}

async function post(fixture, path, body, status) {
  const csrf = await call(fixture, "session/csrf", 200);
  const cookie = csrf.headers.get("set-cookie").split(";")[0];
  return call(fixture, path, status, {
    method: "POST", body: JSON.stringify(body),
    headers: { cookie, "x-csrf-token": JSON.parse(csrf.text).token, "content-type": "application/json" },
  });
}

// Compare the publication and mirrors even when some are absent or stale.
function files(fixture) {
  return readdirSync(fixture.dataDir, { withFileTypes: true })
    .map(entry => [entry.name, entry.isFile() ? read(fixture, entry.name) : null])
    .sort(([a], [b]) => a.localeCompare(b));
}

async function probe(fixture, status, headers = {}) {
  const before = files(fixture);
  for (const method of ["GET", "HEAD"]) {
    const res = await call(fixture, "~ready", status, { method, headers });
    assert.equal(res.text, "");
    assert.equal(res.headers.get("cache-control"), "no-store");
    assert.equal(res.headers.get("set-cookie"), null);
    assert.equal(res.headers.get("x-semaprax-session"), null);
  }
  assert.deepEqual(files(fixture), before);
}

async function stageFailure() {
  const fixture = await start(root, undefined, { restartable: true });
  try {
    await probe(fixture, 204);
    await post(fixture, "member", account, 201);
    const before = snapshot(fixture);
    await probe(fixture, 204);
    await call(fixture, "task", 401);
    for (const method of ["POST", "PUT", "PATCH", "DELETE", "OPTIONS"])
      await call(fixture, "~ready", 405, { method });
    for (const name of ["x-semaprax-source", "x-semaprax-projection"]) {
      const stale = await call(fixture, "~ready", 412, { headers: { [name]: "stale" } });
      assert.equal(stale.headers.get("x-semaprax-source-mismatch"), "1");
    }
    await call(fixture, "~ready", 403, { headers: { origin: "http://other.invalid" } });
    assert.equal(snapshot(fixture), before);

    // Blocking staging alone must not change readiness. Only the failed
    // publication changes it, and removing the obstacle cannot clear it.
    const blocker = join(fixture.dataDir, "state.json.tmp");
    mkdirSync(blocker);
    try {
      await probe(fixture, 204);
      const failed = await post(fixture, "session", credentials, 500);
      assert.equal(failed.headers.get("set-cookie"), null);
      await probe(fixture, 503);
    } finally { rmdirSync(blocker); }
    await call(fixture, "session", 401);
    await probe(fixture, 503);
    assert.equal(snapshot(fixture), before);

    const signed = await post(fixture, "session", credentials, 200);
    const headers = { cookie: signed.headers.get("set-cookie").split(";")[0] };
    await probe(fixture, 204);
    await probe(fixture, 204, headers);
    await call(fixture, "session", 200, { headers });
    await call(fixture, "session", 401);
    const saved = JSON.parse(snapshot(fixture));
    assert.equal(Object.keys(JSON.parse(saved.auth).sessions).length, 1);
    assert.equal(saved.audit, JSON.parse(before).audit);
  } finally { await stop(fixture); }
}

async function mirrorFailure() {
  const preload = new URL("./tests/recovery-fault.mjs", import.meta.url);
  let fixture = await start(root, undefined, { restartable: true, preload });
  try {
    await probe(fixture, 204);
    const result = await post(fixture, "member", account, 503);
    assert.equal(JSON.parse(result.text).committed, true);
    const committed = snapshot(fixture);
    assert.equal(existsSync(join(fixture.dataDir, "db.json")), false);
    await probe(fixture, 503);
    fixture = await fixture.restart();
    await probe(fixture, 204);
    await call(fixture, "session", 401);
    assert.equal(snapshot(fixture), committed);
    const state = JSON.parse(committed);
    for (const [file, contents] of [["db.json", state.db], ["auth.json", state.auth], ["audit.jsonl", state.audit]])
      assert.equal(read(fixture, file), contents, file);
  } finally { await stop(fixture); }
}

await stageFailure();
await mirrorFailure();
console.log("Workboard readiness, failed staging, save retry and mirror recovery passed");
