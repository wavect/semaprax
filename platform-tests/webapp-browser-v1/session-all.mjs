// node session-all.mjs WORKBOARD_ROOT
import assert from "node:assert/strict";
import { mkdirSync, readFileSync, rmdirSync } from "node:fs";
import { join } from "node:path";
import { start, stop } from "./tests/fixture.mjs";

// Enable the mirror fault only on restart, after ordinary sign-ins and saves.
const fault = new URL("./tests/recovery-fault.mjs", import.meta.url);
const preload = new URL("data:text/javascript," + encodeURIComponent(`
  import { existsSync } from "node:fs";
  import { join } from "node:path";
  const data = process.argv[process.argv.indexOf("--data") + 1];
  if (existsSync(join(data, "state.json"))) await import(${JSON.stringify(fault.href)});
`));
let fixture = await start(process.argv[2], undefined, { restartable: true, preload });
const read = name => readFileSync(join(fixture.dataDir, name), "utf8");
const state = () => read("state.json");
const password = "workboard-passphrase";
const owner = "owner@example.test", viewer = "viewer@example.test";

async function call(method, path, status, { cookie, pin, body, csrf = true } = {}) {
  const headers = cookie ? { cookie } : {};
  if (pin) headers["x-semaprax-session"] = pin;
  if (method !== "GET" && csrf) {
    const seed = await call("GET", "session/csrf", 200, { cookie });
    headers.cookie = [cookie, seed.cookie].filter(Boolean).join("; ");
    headers["x-csrf-token"] = seed.data.token;
  }
  if (body) headers["content-type"] = "application/json";
  const response = await fetch(fixture.baseURL + "api/" + path, {
    method, headers, body: JSON.stringify(body), redirect: "error", signal: AbortSignal.timeout(10000),
  });
  const text = await response.text();
  assert.equal(response.status, status, method + " " + path);
  if (path === "session/all" || path === "session/others") {
    assert.equal(response.headers.get("set-cookie"), null);
    assert.equal(response.headers.get("cache-control"), "no-store");
  }
  if (status === 204) assert.equal(text, "");
  return {
    data: text && JSON.parse(text), pin: response.headers.get("x-semaprax-session"),
    cookie: response.headers.get("set-cookie")?.split(";")[0],
    allow: response.headers.get("allow"),
  };
}

async function current(cookie, email) {
  const { data, pin } = await call("GET", "session", 200, { cookie });
  if (email) assert.equal(data.email, email);
  else assert.deepEqual(data, { setup: true });
  assert.match(pin, /^[a-f0-9]{64}$/);
  return pin;
}

async function login(email) {
  const before = Date.now();
  const { cookie } = await call("POST", "session", 200, { body: { login: email, password } });
  const after = Date.now();
  assert.ok(cookie);
  const pin = await current(cookie, email);
  const { data } = await call("GET", "session/all", 200, { cookie, pin });
  assert.ok(Number.isSafeInteger(data.issuedAt) && before <= data.issuedAt && data.issuedAt <= after);
  return { cookie, pin, issuedAt: data.issuedAt };
}

async function count(session, active) {
  const { issuedAt } = session;
  const { data } = await call("GET", "session/all", 200, session);
  assert.deepEqual(data, { active, issuedAt, expiresAt: issuedAt + 8 * 60 * 60 * 1000 });
}

async function revoked(session) {
  await call("GET", "session", 401, { cookie: session.cookie });
  await call("GET", "session/all", 401, session);
}

try {
  const setup = await current();
  for (const method of ["GET", "DELETE"]) await call(method, "session/all", 401, { pin: setup });
  await call("POST", "member", 201, { body: { email: owner, active: true, viewer: false, password } });
  const admin = await login(owner);
  await call("POST", "member", 201, {
    cookie: admin.cookie, body: { email: viewer, active: true, viewer: true, password },
  });
  const first = await login(viewer);
  await count(first, 1);
  const second = await login(viewer);
  const before = state();
  await count(admin, 1);
  await count(first, 2);
  await count(second, 2);
  for (const method of ["GET", "DELETE"]) {
    await call(method, "session/all", 401, { pin: first.pin });
    await call(method, "session/all", 401, { cookie: first.cookie });
    // Another session of the very same account is still a stale binding.
    await call(method, "session/all", 401, { cookie: second.cookie, pin: first.pin });
  }
  await call("DELETE", "session/all", 403, { ...first, csrf: false });
  await call("DELETE", "session/all?account=1", 404, first);
  await call("DELETE", "session/all", 400, { ...first, body: { id: 1 } });
  await call("POST", "session/all", 405, first);
  assert.equal((await call("GET", "session/others", 405, first)).allow, "DELETE");
  await call("DELETE", "session/others", 401, { pin: first.pin });
  await call("DELETE", "session/others", 401, { cookie: first.cookie });
  await call("DELETE", "session/others", 401, { cookie: second.cookie, pin: first.pin });
  await call("DELETE", "session/others", 403, { ...first, csrf: false });
  await call("DELETE", "session/others?account=1", 404, first);
  await call("DELETE", "session/others", 400, { ...first, body: { id: 1 } });
  assert.equal(state(), before);

  const blocker = join(fixture.dataDir, "state.json.tmp");
  mkdirSync(blocker);
  try {
    await call("DELETE", "session/all", 500, first);
    assert.equal(state(), before);
    await count(first, 2);
    await count(second, 2);
    await count(admin, 1);
    await call("DELETE", "session/others", 500, first);
    assert.equal(state(), before);
    await count(first, 2);
    await count(second, 2);
    await count(admin, 1);
  } finally { rmdirSync(blocker); }

  await call("DELETE", "session/all", 204, first);
  await revoked(first);
  await revoked(second);
  await count(admin, 1);
  const fresh = await login(viewer);
  const other = await login(viewer);
  await count(fresh, 2);
  await count(other, 2);
  await call("DELETE", "session/others", 204, fresh);
  await count(fresh, 1);
  await revoked(other);
  await count(admin, 1);
  fixture = await fixture.restart();
  await revoked(first);
  await revoked(second);
  await revoked(other);
  await call("GET", "session/all", 401, fresh);
  fresh.pin = await current(fresh.cookie, viewer);
  admin.pin = await current(admin.cookie, owner);
  await count(fresh, 1);
  await count(admin, 1);

  const previous = JSON.parse(state());
  const result = await call("DELETE", "session/all", 503, admin);
  assert.equal(result.data.committed, true);
  await revoked(admin);
  await count(fresh, 1);
  const saved = JSON.parse(state());
  assert.equal(saved.db, previous.db);
  assert.equal(saved.audit, previous.audit);
  assert.equal(read("auth.json"), previous.auth);
  assert.notEqual(saved.auth, previous.auth);
  fixture = await fixture.restart();
  assert.equal(read("auth.json"), saved.auth);
  await revoked(admin);
  fresh.pin = await current(fresh.cookie, viewer);
  await count(fresh, 1);
  console.log("Account session counts, bound revocation, rollback and mirror recovery passed");
} finally { await stop(fixture); }
