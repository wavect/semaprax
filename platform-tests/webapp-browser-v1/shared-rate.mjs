import { pathToFileURL } from "node:url";
// node shared-rate.mjs /absolute/path/to/generated/workboard
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { DatabaseSync } from "node:sqlite";

assert.equal(process.argv.length, 3, "pass the generated Workboard directory");
const site = resolve(process.argv[2]);
const scratch = mkdtempSync(join(tmpdir(), "semaprax-shared-rate-"));
const data = join(scratch, "data");
const account = { email: "owner@example.test", active: true, viewer: false, password: "workboard-passphrase" };
const target = "limited@example.test";
const children = [];

async function start() {
  const child = spawn(process.execPath, [join(site, "server.mjs"), "--data", data,
    "--host", "127.0.0.1", "--port", "0", "--shared-sqlite"], { stdio: ["ignore", "pipe", "pipe"] });
  const closed = once(child, "close");
  const server = { child, closed };
  children.push(server);
  let output = "";
  server.base = await new Promise((ok, fail) => {
    const timer = setTimeout(() => fail(new Error("server startup timed out")), 10000);
    child.once("error", error => { clearTimeout(timer); fail(error); });
    child.once("exit", code => { clearTimeout(timer); fail(new Error(`server exited before ready: ${code}`)); });
    const read = chunk => {
      output += chunk.toString();
      const match = /listening on (http:\/\/127\.0\.0\.1:\d+\/)/.exec(output);
      if (match) { clearTimeout(timer); ok(match[1]); }
    };
    child.stdout.on("data", read);
    child.stderr.on("data", read);
  });
  return server;
}

async function stop(server) {
  if (server.child.exitCode === null && server.child.signalCode === null) {
    server.child.kill("SIGTERM");
    const timer = setTimeout(() => server.child.kill("SIGKILL"), 3000);
    try { await server.closed; } finally { clearTimeout(timer); }
  }
}

async function login(server, name, password, forwarded) {
  const csrf = await fetch(new URL("api/session/csrf", server.base), { signal: AbortSignal.timeout(10000) });
  assert.equal(csrf.status, 200);
  const cookie = csrf.headers.get("set-cookie")?.split(";")[0];
  assert.ok(cookie);
  const token = (await csrf.json()).token;
  const response = await fetch(new URL("api/session", server.base), {
    method: "POST", redirect: "error", signal: AbortSignal.timeout(10000),
    headers: { cookie, "x-csrf-token": token, "content-type": "application/json",
      "x-forwarded-for": forwarded, "x-real-ip": forwarded },
    body: JSON.stringify({ login: name, password }),
  });
  await response.arrayBuffer();
  return response;
}

try {
  mkdirSync(data, { mode: 0o700 });
  const init = spawnSync(process.execPath, [join(site, "server.mjs"), "--init-account", "--shared-sqlite", "--data", data],
    { input: JSON.stringify(account), encoding: "utf8", timeout: 10000 });
  assert.ifError(init.error);
  assert.equal(init.status, 0, init.stderr);
  let first = await start();
  const second = await start();
  for (let i = 0; i < 3; i++) {
    const response = await login(i % 2 ? second : first, target, "wrong-passphrase", `192.0.2.${i + 1}`);
    assert.equal(response.status, 401);
  }
  const raced = await Promise.all([
    login(first, target, "wrong-passphrase", "192.0.2.4"),
    login(second, target, "wrong-passphrase", "192.0.2.5"),
    login(second, target, "wrong-passphrase", "192.0.2.6"),
  ]);
  assert.deepEqual(raced.map(r => r.status).sort((a, b) => a - b), [401, 401, 429]);
  assert.match(raced.find(r => r.status === 429).headers.get("retry-after") || "", /^[1-9][0-9]*$/);
  await stop(first);
  first = await start();
  const blocked = await login(first, target, "wrong-passphrase", "198.51.100.90");
  assert.equal(blocked.status, 429);
  assert.match(blocked.headers.get("retry-after") || "", /^[1-9][0-9]*$/);
  assert.equal((await login(second, account.email, account.password, "198.51.100.91")).status, 200);

  const db = new DatabaseSync(join(data, "shared.sqlite"), { readOnly: true });
  try {
    const columns = db.prepare("PRAGMA table_info(shared_attempts)").all().map(row => row.name);
    assert.deepEqual(columns, ["bucket", "until_ms", "attempts"]);
    const rows = db.prepare("SELECT bucket, until_ms, attempts FROM shared_attempts").all();
    // Six admitted attempts share one socket peer despite distinct
    // forwarding headers. Only the two login names split the budget.
    assert.deepEqual(rows.map(row => row.attempts).sort(), [1, 5, 6]);
    for (const row of rows) {
      assert.match(row.bucket, /^[0-9a-f]{64}$/);
      for (const secret of [target, account.email, "127.0.0.1", "192.0.2.", "198.51.100."])
        assert.ok(!row.bucket.includes(secret));
      assert.ok(Number.isSafeInteger(row.until_ms) && Number.isSafeInteger(row.attempts));
    }
  } finally { db.close(); }
  await stop(first);
  await stop(second);
  const { openSharedStore } = await import(pathToFileURL(join(site, "state.mjs")));
  const { security } = await import(pathToFileURL(join(site, "security.mjs")));
  const { projectionDigest } = await import(pathToFileURL(join(site, "schema.js")));
  const store = await openSharedStore(data, projectionDigest, false);
  const busy = new DatabaseSync(join(data, "shared.sqlite"));
  try {
    let now = Date.now() + 120000;
    const generation = store.read().generation;
    const auth = security({ sharedSecret: store.read().secret, sharedAttempt: store.attempt, now: () => now });
    const check = (name = "owner") => auth.attempt("192.0.2.1", name);
    for (let i = 0; i < 5; i++) assert.equal(check(), true);
    now += 59999;
    assert.equal(check(), false);
    now += 1;
    assert.equal(check(), true);
    for (let i = 0; i < 19; i++) assert.equal(check("different-" + i), true);
    assert.equal(check("other"), false);
    now += 60000;
    busy.exec("BEGIN IMMEDIATE");
    try { assert.equal(check(), false); } finally { busy.exec("ROLLBACK"); }
    assert.equal(check(), true);
    assert.equal(store.read().generation, generation);
    // Saturation cannot evict an active budget. Use synthetic private
    // entries to avoid thousands of separately committed transactions.
    busy.exec("WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i < 4094) INSERT INTO shared_attempts SELECT printf('%064x', i), 9007199254740991, 1 FROM n");
    assert.equal(check("one-too-many"), false);
    assert.equal(check(), true);
  } finally { busy.close(); store.close(); }
  console.log("shared sign-in rate limit passed");
} finally {
  for (const server of children.reverse()) await stop(server);
  rmSync(scratch, { recursive: true, force: true });
}
