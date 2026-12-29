// node init-account.mjs /path/to/generated/workboard (Node.js 22+)
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const script = resolve(process.argv[2], "server.mjs");
const root = mkdtempSync(join(tmpdir(), "semaprax-init-"));
const observer = join(root, "observe.mjs"), data = join(root, "data");
const member = { email: "worker@example.test", active: true, viewer: false };
const password = randomBytes(24).toString("hex");
const body = (fields = {}) => JSON.stringify({ ...member, password, ...fields });
const read = file => readFileSync(join(data, file), "utf8");
const checkSecret = text => assert.ok(!text.includes(password), "plaintext password leaked");

function init(dir, input, success = false, ...flags) {
  const result = spawnSync(process.execPath, ["--import", pathToFileURL(observer).href, script,
    "--init-account", "--data", dir, ...flags], {
    input, encoding: "utf8", timeout: 10000, stdio: ["pipe", "pipe", "pipe", "pipe"],
  });
  assert.ifError(result.error);
  assert.equal(result.signal, null);
  checkSecret(result.stdout + result.stderr);
  assert.equal(result.status === 0, success, "unexpected initializer exit " + result.status);
  assert.equal(result.output[3], success ? "publish" : "");
}

async function serve(dir, check) {
  const child = spawn(process.execPath, [script, "--data", dir, "--port", "0"],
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
        if (match) { clearTimeout(timer); ok(match[1] + "/api/session"); }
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

async function signIn(url) {
  const call = async (path, status, options) => {
    const res = await fetch(url + path, { ...options, redirect: "error", signal: AbortSignal.timeout(10000) });
    const text = await res.text();
    checkSecret(text);
    assert.equal(res.status, status);
    return { value: JSON.parse(text), cookie: res.headers.get("set-cookie")?.split(";")[0] };
  };
  await call("", 401);
  const seed = await call("/csrf", 200);
  const login = await call("", 200, {
    method: "POST", body: JSON.stringify({ login: member.email, password }),
    headers: { cookie: seed.cookie, "x-csrf-token": seed.value.token, "content-type": "application/json" },
  });
  assert.match(login.cookie, /^sid=[0-9a-f]{64}$/);
  const session = await call("", 200, { headers: { cookie: login.cookie } });
  assert.deepEqual(session.value, { id: 1, ...member });
}

try {
  // Observe the actual publication boundary and even short-lived listeners.
  writeFileSync(observer, `
    import fs from "node:fs";
    import { Server } from "node:net";
    import { basename } from "node:path";
    import { syncBuiltinESMExports } from "node:module";
    const rename = fs.renameSync;
    fs.renameSync = (from, to) => {
      rename(from, to);
      if (basename(to) === "state.json") fs.writeSync(3, "publish");
    };
    Server.prototype.listen = () => { fs.writeSync(3, "listen"); throw Error("unexpected listen"); };
    syncBuiltinESMExports();
  `);
  const bad = join(root, "invalid");
  const invalidUtf8 = Buffer.from(body());
  invalidUtf8[invalidUtf8.indexOf("worker")] = 0xff;
  for (const input of [
    "", body().slice(0, -1), body() + body(), invalidUtf8,
    body().replace('"email":', '"e\\u006dail":"other@example.test","email":'),
    body().replace('"password":', '"pass\\u0077ord":"another-secret","password":'),
    body().padEnd((1 << 20) + 1), body({ active: false }), body({ email: "invalid" }),
    body({ viewer: "false" }), body({ viewer: undefined }), body({ id: 1 }),
    body({ password: undefined }), body({ password: "short" }),
  ]) {
    init(bad, input);
    if (existsSync(bad)) assert.deepEqual(readdirSync(bad), []);
  }
  for (const flags of [["--setup"], ["--migrate"], ["--host", "127.0.0.1"], ["--port", "0"], ["--self-test"]]) {
    init(bad, body(), false, ...flags);
    if (existsSync(bad)) assert.deepEqual(readdirSync(bad), []);
  }
  const busy = join(root, "busy");
  await serve(busy, () => {
    const owner = join(busy, ".writer-lock", "owner.json");
    const before = readFileSync(owner, "utf8");
    init(busy, body());
    assert.equal(readFileSync(owner, "utf8"), before);
    assert.deepEqual(readdirSync(busy), [".writer-lock"]);
  });

  init(data, body() + "\n", true);
  assert.deepEqual(readdirSync(data).sort(), ["audit.jsonl", "auth.json", "db.json", "state.json"]);
  const snapshot = read("state.json");
  checkSecret(snapshot);
  const state = JSON.parse(snapshot);
  assert.deepEqual(state, { version: 1, db: read("db.json"), auth: read("auth.json"), audit: read("audit.jsonl") });
  const db = JSON.parse(state.db), auth = JSON.parse(state.auth);
  assert.deepEqual(db.rows.member, [{ id: "1", ...member }]);
  assert.equal(db.next.member, "2");
  assert.deepEqual(auth.sessions, {});
  assert.deepEqual(Object.keys(auth.passwords), ["1"]);
  assert.match(auth.passwords["1"], /^[0-9a-f]{32}:[0-9a-f]{64}$/);
  const event = JSON.parse(state.audit);
  assert.equal(event.entity, "member");
  assert.equal(event.action, "create");
  assert.equal(event.id, 1);
  assert.deepEqual(event.changes.password, [null, "changed"]);
  assert.ok(!state.audit.includes(auth.passwords["1"]));

  // Refuse existing publications before repairing mirrors, and legacy data
  // even when a snapshot does not exist.
  writeFileSync(join(data, "auth.json"), "stale");
  init(data, body({ email: "replacement@example.test" }));
  assert.equal(read("state.json"), snapshot);
  assert.equal(read("auth.json"), "stale");
  const legacy = join(root, "legacy");
  mkdirSync(legacy);
  writeFileSync(join(legacy, "db.json"), state.db);
  init(legacy, body());
  assert.deepEqual(readdirSync(legacy), ["db.json"]);
  assert.equal(readFileSync(join(legacy, "db.json"), "utf8"), state.db);

  await serve(data, signIn);
  checkSecret(read("state.json"));
  assert.equal(read("audit.jsonl"), state.audit);
  console.log("Workboard offline account initialization, refusals and HTTP sign-in passed");
} finally {
  rmSync(root, { recursive: true, force: true });
}
