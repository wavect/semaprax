// node password-work.mjs /path/to/generated/workboard (Node.js 22+)
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const script = resolve(process.argv[2], "server.mjs");
const root = mkdtempSync(join(tmpdir(), "semaprax-password-work-"));
const data = join(root, "data"), preload = join(root, "hold.mjs");
const snapshot = () => readFileSync(join(data, "state.json"), "utf8");
const actor = { email: "actor@example.test", active: true, viewer: false, password: "actor-password" };
const member = { email: "member@example.test", active: true, viewer: false, password: "initial-password" };
const changed = { ...member, password: "changed-password" };

// Only the child loads this observer. Run the real derivation and delay
// delivering its result, never passing credentials or derived bytes over IPC.
const observer = `
  import crypto from "node:crypto";
  import { syncBuiltinESMExports } from "node:module";
  const derive = crypto.scrypt, held = [];
  let holdNext = false, started = 0;
  crypto.scrypt = (...args) => {
    started++;
    const hold = holdNext;
    holdNext = false;
    const done = args.pop();
    return derive(...args, (error, key) => {
      if (!hold || error) return done(error, key);
      held.push(() => done(null, key));
      process.send("held");
    });
  };
  syncBuiltinESMExports();
  process.on("message", command => {
    if (command === "arm") { holdNext = true; process.send("armed"); }
    if (command === "status") process.send({ started, held: held.length });
    if (command === "release") for (const deliver of held.splice(0)) deliver();
  });
`;

async function request(base, path, status, cookie = "", method = "GET", body, pin) {
  const headers = { cookie };
  if (pin) headers["x-semaprax-session"] = pin;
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
  assert.equal(res.status, status, method + " " + path + " returned " + res.status);
  return { value: text && JSON.parse(text), cookie: res.headers.get("set-cookie")?.split(";")[0],
    pin: res.headers.get("x-semaprax-session"), retry: res.headers.get("retry-after") };
}

async function exercise(child, base, mode) {
  const receive = async () => (await once(child, "message", { signal: AbortSignal.timeout(10000) }))[0];
  const control = command => {
    const reply = receive();
    child.send(command);
    return reply;
  };
  async function hold(start) {
    assert.equal(await control("arm"), "armed");
    const ready = receive(), response = start();
    const early = response.then(() => "request completed before scrypt release");
    assert.equal(await Promise.race([ready, early]), "held");
    return () => response;
  }
  const login = ({ email, password }, status) =>
    request(base, "session", status, "", "POST", { login: email, password });
  const session = async account => {
    const { cookie } = await login(account, 200);
    const { pin } = await request(base, "session", 200, cookie);
    assert.match(pin, /^[a-f0-9]{64}$/);
    return { cookie, pin };
  };
  const change = ({ cookie, pin }, current, next, status) =>
    request(base, "session/password", status, cookie, "POST",
      { current_password: current, new_password: next }, pin);
  const supplementary = "😀🚀";
  if (mode === "self-revoke") {
    for (const stage of [1, 2]) {
      const signed = await session(changed);
      const before = await control("status");
      const pending = await hold(() => change(signed, changed.password, supplementary, 401));
      if (stage === 2) {
        // Arm preparation before releasing the completed verification.
        assert.equal(await control("arm"), "armed");
        const ready = receive();
        child.send("release");
        assert.equal(await Promise.race([ready, pending().then(() => "early response")]), "held");
      }
      const stalled = { started: before.started + stage, held: 1 };
      assert.deepEqual(await control("status"), stalled);
      await request(base, "session/all", 204, signed.cookie, "DELETE", undefined, signed.pin);
      const revoked = snapshot();
      child.send("release");
      assert.equal((await pending()).cookie, undefined);
      assert.deepEqual(await control("status"), { ...stalled, held: 0 });
      assert.ok(snapshot() === revoked, "unexpected persistence change");
      await request(base, "session", 401, signed.cookie);
    }
    await login(changed, 200);
    return;
  }
  if (mode === "self-login" || mode === "self-admin") {
    const unicode = { ...changed, password: supplementary };
    const editing = mode === "self-admin";
    const [current, next] = editing ? [unicode, changed] : [changed, unicode];
    const signed = await session(current);
    const admin = editing && await session(actor);
    const pending = await hold(() => editing
      ? request(base, "member/2", 409, admin.cookie, "PUT", member, admin.pin)
      : login(current, 401));
    await change(signed, current.password, next.password, 204);
    const published = snapshot();
    child.send("release");
    const denied = await pending();
    assert.equal(denied.cookie, undefined);
    assert.ok(snapshot() === published, "unexpected persistence change");
    await request(base, "session", 401, signed.cookie);
    if (editing) await request(base, "session", 200, admin.cookie);
    await login(current, 401);
    await login(next, 200);
    return;
  }
  if (mode === "self-unicode") {
    const admin = await session(actor);
    const account = { ...member, email: "unicode@example.test", password: "abcde\ufffd" };
    const malformed = ["abcde\ud800", "abcde\udfff"];
    const invalid = ["😀雪", ...malformed];
    assert.equal(Buffer.byteLength(supplementary), 8);
    assert.equal(Buffer.byteLength(invalid[0]), 7);
    const before = snapshot();
    for (const password of invalid) {
      await request(base, "member", 400, admin.cookie, "POST", { ...account, password }, admin.pin);
      await request(base, "member/2", 400, admin.cookie, "PUT", { ...changed, password }, admin.pin);
    }
    assert.ok(snapshot() === before, "unexpected persistence change");
    await request(base, "member", 201, admin.cookie, "POST", account, admin.pin);
    // Each malformed sign-in string would encode to the account's
    // real password if Node silently replaced lone halves with U+FFFD.
    for (const password of malformed) {
      const denied = await login({ ...account, password }, 401);
      assert.equal(denied.cookie, undefined);
    }
    const signed = await session(account);
    const prior = snapshot();
    for (const password of invalid) {
      await change(signed, password, supplementary, 400);
      await change(signed, account.password, password, 400);
    }
    assert.ok(snapshot() === prior, "unexpected persistence change");
    await change(signed, account.password, supplementary, 204);
    await login({ ...account, password: supplementary }, 200);
    await request(base, "member/2", 200, admin.cookie, "PUT", { ...changed, password: supplementary }, admin.pin);
    await login({ ...changed, password: supplementary }, 200);
    return;
  }
  if (mode === "setup") {
    const first = await hold(() => request(base, "member", 401, "", "POST", member));
    await request(base, "member", 201, "", "POST", actor);
    child.send("release");
    await first();
    const state = JSON.parse(readFileSync(join(root, "first", "state.json"), "utf8"));
    assert.deepEqual(JSON.parse(state.db).rows.member.map(row => row.email), [actor.email]);
    assert.deepEqual(Object.keys(JSON.parse(state.auth).passwords), ["1"]);
    assert.equal(state.audit.trimEnd().split("\n").length, 1);
    return;
  }
  if (mode === "revoke") {
    const signedIn = await login(actor, 200);
    const { pin } = await request(base, "session", 200, signedIn.cookie);
    // Hold two correct password checks across the same publication.
    // Only the check for the affected account may be invalidated.
    const revoked = await hold(() => login(actor, 401));
    const unaffected = await hold(() => login(changed, 200));
    await request(base, "session/all", 204, signedIn.cookie, "DELETE", undefined, pin);
    child.send("release");
    const denied = await revoked();
    assert.equal(denied.cookie, undefined);
    assert.deepEqual(denied.value, { error: "invalid sign-in" });
    const allowed = await unaffected();
    assert.equal((await request(base, "session", 200, allowed.cookie)).value.id, 2);
    await request(base, "session", 401, signedIn.cookie);
    const again = await login(actor, 200);
    assert.equal((await request(base, "session", 200, again.cookie)).value.id, 1);
    return;
  }
  if (mode === "restart") {
    await login(member, 401);
    const fresh = await login(changed, 200);
    assert.equal((await request(base, "session", 200, fresh.cookie)).value.id, 2);
    return;
  }
  const writer = (await login(actor, 200)).cookie;
  assert.match(writer, /^sid=[0-9a-f]{64}$/);
  assert.equal((await request(base, "member", 201, writer, "POST", member)).value.id, 2);

  // The old credential matched when this derivation started.
  const stale = await hold(() => login(member, 401));
  await request(base, "member/2", 200, writer, "PUT", changed);
  const updated = snapshot();
  child.send("release");
  const denied = await stale();
  assert.equal(denied.cookie, undefined);
  assert.deepEqual(denied.value, { error: "invalid sign-in" });
  assert.ok(snapshot() === updated, "unexpected persistence change");

  // A concurrent password-only edit does not affect the public row tag.
  // Never let an earlier request overwrite the new credential silently.
  const replaced = await hold(() => request(base, "member/2", 409, writer, "PUT", member));
  await request(base, "member/2", 200, writer, "PUT", changed);
  const latest = snapshot();
  child.send("release");
  await replaced();
  assert.ok(snapshot() === latest, "unexpected persistence change");

  // Writes and unknown logins must share the same two slots. A third
  // request must finish before release, without starting another scrypt.
  const write = await hold(() => request(base, "member/2", 401, writer, "PUT",
    { ...member, password: "never-committed" }));
  const unknown = await hold(() => login({ ...actor, email: "unknown@example.test" }, 401));
  const busy = await control("status");
  assert.equal(busy.held, 2);
  assert.equal((await request(base, "session", 200, writer)).value.email, actor.email);
  const excess = await login(changed, 503);
  assert.equal(excess.retry, "1");
  assert.equal(excess.cookie, undefined);
  assert.deepEqual(await control("status"), busy);
  assert.ok(snapshot() === latest, "unexpected persistence change");

  await request(base, "session", 204, writer, "DELETE");
  const signedOut = snapshot();
  child.send("release");
  await write();
  assert.deepEqual((await unknown()).value, denied.value);
  assert.deepEqual(await control("status"), { started: busy.started, held: 0 });
  assert.ok(snapshot() === signedOut, "unexpected persistence change");
  await request(base, "session", 401, writer);
  const fresh = await login(changed, 200);
  assert.equal((await request(base, "session", 200, fresh.cookie)).value.id, 2);
}

async function serve(mode) {
  const args = mode === "setup" ? ["--setup", "--data", join(root, "first")] : ["--data", data];
  if (mode.startsWith("self-")) args.push("--self-service-password");
  const child = spawn(process.execPath, ["--import", pathToFileURL(preload).href, script,
    ...args, "--port", "0"], { stdio: ["ignore", "pipe", "inherit", "ipc"] });
  const closed = once(child, "close");
  try {
    const base = await new Promise((ok, fail) => {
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
    await exercise(child, base, mode);
  } finally {
    if (child.connected) child.send("semaprax.webapp.stop.v1");
    const timer = setTimeout(() => child.kill("SIGKILL"), 5000);
    try { assert.deepEqual(await closed, [0, null]); } finally { clearTimeout(timer); }
  }
}

try {
  const init = spawnSync(process.execPath, [script, "--init-account", "--data", data],
    { input: JSON.stringify(actor), timeout: 10000 });
  assert.ifError(init.error);
  assert.equal(init.status, 0);
  writeFileSync(preload, observer);
  await serve("setup");
  await serve("ordinary");
  await serve("restart");
  await serve("revoke");
  await serve("self-revoke");
  await serve("self-login");
  await serve("self-admin");
  await serve("self-unicode");
  console.log("Workboard setup race, stale login, revoked writer, two-slot admission, restart, password races and Unicode passed");
} finally {
  rmSync(root, { recursive: true, force: true });
}
