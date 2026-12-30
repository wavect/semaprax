// node session-age.mjs /path/to/generated/workboard (Node.js 22+)
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { once } from "node:events";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const script = resolve(process.argv[2], "server.mjs");
const dir = mkdtempSync(join(tmpdir(), "semaprax-session-age-"));
const clock = join(dir, "clock.mjs"), state = join(dir, "data", "state.json");
const setTime = time => writeFileSync(join(dir, "now"), String(time));
const snapshot = () => JSON.parse(readFileSync(state, "utf8"));
const auth = () => JSON.parse(snapshot().auth);
const digest = cookie => createHash("sha256").update(cookie.slice(4)).digest("hex");
const email = "worker@example.test", password = "workboard-local";
let base;

async function serve(check) {
  const child = spawn(process.execPath, ["--import", pathToFileURL(clock).href, script,
    "--host", "127.0.0.1", "--port", "0", "--data", join(dir, "data"), "--setup"],
    { stdio: ["ignore", "pipe", "inherit", "ipc"] });
  try {
    base = await new Promise((ok, fail) => {
      let output = "";
      const timer = setTimeout(() => fail(new Error("server startup timed out")), 10000);
      child.once("error", fail);
      child.once("exit", code => { clearTimeout(timer); fail(new Error("server exit " + code)); });
      child.stdout.on("data", chunk => {
        output += chunk;
        const match = /listening on (http:\/\/127\.0\.0\.1:\d+)\//.exec(output);
        if (match) { clearTimeout(timer); ok(match[1] + "/api/"); }
      });
    });
    await check();
  } finally {
    if (child.connected) {
      const exited = once(child, "exit");
      child.send("semaprax.webapp.stop.v1");
      const timer = setTimeout(() => child.kill("SIGKILL"), 5000);
      try { assert.deepEqual(await exited, [0, null]); } finally { clearTimeout(timer); }
    }
  }
}

async function call(path, status, options) {
  const res = await fetch(base + path, { ...options, redirect: "error", signal: AbortSignal.timeout(10000) });
  const text = await res.text();
  assert.equal(res.status, status, path + " " + text);
  const remaining = res.headers.get("x-semaprax-session-remaining-ms");
  if (path !== "session" || (options?.method && options.method !== "GET") || status !== 200)
    assert.equal(remaining, null, "remaining time leaked on " + path);
  return { text, cookie: res.headers.get("set-cookie")?.split(";")[0], pin: res.headers.get("x-semaprax-session"), remaining };
}
async function post(path, status, body) {
  const seed = await call("session/csrf", 200);
  const headers = { cookie: seed.cookie, "x-csrf-token": JSON.parse(seed.text).token, "content-type": "application/json" };
  return (await call(path, status, { method: "POST", headers, body: JSON.stringify(body) })).cookie;
}
const login = () => post("session", 200, { login: email, password });
const access = (cookie, status) => call("session", status, { headers: { cookie } });

const start = 1800000000000, end = start + 8 * 60 * 60 * 1000;
let original, fresh;
try {
  // Only the child sees the fixture clock. No server flag or real-time waits.
  writeFileSync(clock, `import { readFileSync } from "node:fs";
    Date.now = () => Number(readFileSync(new URL("./now", import.meta.url), "utf8"));`);
  setTime(start);
  await serve(async () => {
    assert.equal((await call("session", 200)).remaining, null); // setup is not a session
    await post("member", 201, { email, password, active: true, viewer: false });
    original = await login();
    await login(); // An untouched expired entry must also disappear on the next write.
    assert.equal(Object.keys(auth().sessions).length, 2);
    assert.deepEqual(auth().sessions[digest(original)], { id: "1", issuedAt: start });
    assert.equal((await access(original, 200)).remaining, "28800000");
    setTime(start + 1234);
    assert.equal((await access(original, 200)).remaining, "28798766");
    assert.equal((await access(original, 200)).remaining, "28798766");
    assert.equal(auth().sessions[digest(original)].issuedAt, start);
  });

  setTime(end - 1);
  await serve(async () => {
    assert.equal((await access(original, 200)).remaining, "1");
    setTime(end);
    await access(original, 401);
    fresh = await login();
    assert.equal((await access(fresh, 200)).remaining, "28800000");
    assert.deepEqual(auth().sessions, { [digest(fresh)]: { id: "1", issuedAt: end } });
  });

  // Edit the authoritative publication between runs. Startup repairs the mirrors.
  const passwords = auth().passwords;
  writeFileSync(state, JSON.stringify({ ...snapshot(), auth: JSON.stringify({
    version: 1, passwords, sessions: { [digest(fresh)]: "1" },
  }) }));
  await serve(async () => {
    await access(fresh, 401);
    fresh = await login();
    assert.deepEqual(auth(), { version: 2, passwords, sessions: { [digest(fresh)]: { id: "1", issuedAt: end } } });
  });

  const mixed = auth();
  const invalid = [end + 1, String(end), end - 0.5, null, undefined].map((issuedAt, i) => {
    const cookie = "sid=" + String(i).repeat(64);
    mixed.sessions[digest(cookie)] = { id: "1", issuedAt };
    return cookie;
  });
  writeFileSync(state, JSON.stringify({ ...snapshot(), auth: JSON.stringify(mixed) }));
  await serve(async () => {
    await access(fresh, 200);
    for (const cookie of invalid) await access(cookie, 401);
    const next = await login();
    const record = { id: "1", issuedAt: end };
    assert.deepEqual(auth().sessions, { [digest(fresh)]: record, [digest(next)]: record });

    // Count only live sessions even when the expired entries are still in
    // memory, and leave the authoritative state untouched on both reads.
    setTime(end + 1);
    const latest = await login();
    const before = snapshot(), { pin } = await access(latest, 200);
    const summary = async () => JSON.parse((await call("session/all", 200, {
      headers: { cookie: latest, "x-semaprax-session": pin },
    })).text);
    const cutoff = end + (end - start);
    setTime(cutoff - 1);
    assert.deepEqual(await summary(), { active: 3, issuedAt: end + 1, expiresAt: cutoff + 1 });
    setTime(cutoff);
    assert.deepEqual(await summary(), { active: 1, issuedAt: end + 1, expiresAt: cutoff + 1 });
    assert.deepEqual(snapshot(), before);
  });
  console.log("Workboard session expiry, restart, migration and timestamp checks passed");
} finally {
  rmSync(dir, { recursive: true, force: true });
}
