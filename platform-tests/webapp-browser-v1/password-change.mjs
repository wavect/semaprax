// node password-change.mjs /path/to/generated/workboard (Node.js 22+)
import assert from "node:assert/strict";
import { mkdirSync, readFileSync, rmdirSync } from "node:fs";
import { join, resolve } from "node:path";
import { start, stop } from "./tests/fixture.mjs";

const root = resolve(process.argv[2]);
const endpoint = "session/password";
const owner = "owner@example.test", viewer = "viewer@example.test";
const original = "original-passphrase", replacement = "雪雪é", final = "second-passphrase";
const change = { current_password: original, new_password: replacement };
const fault = new URL("./tests/recovery-fault.mjs", import.meta.url);
const preload = new URL("data:text/javascript," + encodeURIComponent(`
  import { existsSync } from "node:fs";
  import { join } from "node:path";
  const data = process.argv[process.argv.indexOf("--data") + 1];
  if (existsSync(join(data, "fail-mirror"))) await import(${JSON.stringify(fault.href)});
`));
let fixture;
const read = (file = "state.json") => readFileSync(join(fixture.dataDir, file), "utf8");

function redacted(text) {
  for (const secret of [original, replacement, final]) assert.ok(!text.includes(secret), "password exposed");
  assert.ok(!/[0-9a-f]{32}:[0-9a-f]{64}/.test(text), "password hash exposed");
}

async function call(method, path, status, { cookie, pin, body, csrf = true } = {}) {
  const headers = cookie ? { cookie } : {};
  if (pin) headers["x-semaprax-session"] = pin;
  if (method === "POST" && csrf) {
    const seed = await call("GET", "session/csrf", 200, { cookie });
    headers.cookie = [cookie, seed.cookie].filter(Boolean).join("; ");
    headers["x-csrf-token"] = seed.data.token;
  }
  if (body !== undefined) headers["content-type"] = "application/json";
  const response = await fetch(fixture.baseURL + "api/" + path, {
    method, headers, body: typeof body === "string" ? body : JSON.stringify(body),
    redirect: "error", signal: AbortSignal.timeout(10000),
  });
  const text = await response.text();
  redacted(text);
  assert.equal(response.status, status, method + " " + path + " returned " + response.status);
  if (path.startsWith(endpoint)) {
    assert.equal(response.headers.get("set-cookie"), null);
    assert.equal(response.headers.get("cache-control"), "no-store");
  }
  if (status === 204) assert.equal(text, "");
  if (status === 429) assert.equal(response.headers.get("retry-after"), "60");
  return {
    data: text && JSON.parse(text), headers: response.headers,
    cookie: response.headers.get("set-cookie")?.split(";")[0],
  };
}

const post = (session, status, body = change) => call("POST", endpoint, status, { ...session, body });
const signIn = (login, password, status) => call("POST", "session", status, { body: { login, password } });
async function bind({ cookie }, email) {
  const { headers, data } = await call("GET", "session", 200, { cookie });
  assert.equal(data.email, email);
  const pin = headers.get("x-semaprax-session");
  assert.match(pin, /^[a-f0-9]{64}$/);
  return { cookie, pin };
}
const login = async (email, password = original) => bind(await signIn(email, password, 200), email);

async function accounts() {
  const member = { email: owner, active: true, viewer: false, password: original };
  await call("POST", "member", 201, { body: member });
  const admin = await login(owner);
  await call("POST", "member", 201, { ...admin, body: { ...member, email: viewer, viewer: true } });
  return { admin, first: await login(viewer), second: await login(viewer) };
}

async function active(session, count, enabled = true) {
  const { data, headers } = await call("GET", "session/all", 200, session);
  assert.equal(headers.get("x-semaprax-password-change"), enabled ? "1" : null);
  assert.equal(data.active, count);
}

function checkPublication(before) {
  const saved = JSON.parse(read());
  assert.equal(saved.db, before.db);
  const previous = JSON.parse(before.auth), auth = JSON.parse(saved.auth);
  assert.ok(auth.passwords["1"] === previous.passwords["1"], "unrelated password changed");
  assert.ok(auth.passwords["2"] !== previous.passwords["2"], "password unchanged");
  assert.deepEqual(auth.sessions, Object.fromEntries(
    Object.entries(previous.sessions).filter(([, session]) => session.id === "1")));
  redacted(saved.audit);
  assert.ok(saved.audit.startsWith(before.audit));
  const entry = JSON.parse(saved.audit.slice(before.audit.length));
  assert.deepEqual({ ...entry, at: null }, {
    seq: before.audit.trimEnd().split("\n").length + 1, at: null, by: 2,
    entity: "member", id: 2, action: "update", changes: { password: [null, "changed"] },
  });
}

async function disabled() {
  fixture = await start(root);
  try {
    const { first } = await accounts();
    await active(first, 2, false);
    const before = read();
    await post(first, 404);
    assert.ok(read() === before, "unexpected persistence change");
  } finally { await stop(fixture); }
}

async function enabled() {
  fixture = await start(root, undefined, { restartable: true, selfServicePassword: true, preload });
  try {
    const setup = await call("GET", "session", 200);
    await post({ pin: setup.headers.get("x-semaprax-session") }, 401);
    let { admin, first, second } = await accounts();
    await active(first, 2);
    const before = read();
    await call("GET", endpoint, 405, first);
    await call("POST", endpoint + "?id=1", 404, { ...first, body: change });
    await post({ pin: first.pin }, 401);
    await post({ cookie: first.cookie }, 401);
    await post({ cookie: first.cookie, pin: second.pin }, 401);
    await post({ ...first, csrf: false }, 403);
    for (const body of [
      "{", {}, JSON.stringify(change).replace("{", '{"new_password":"ignored-value",'), { ...change, id: 1 }, { ...change, login: owner },
      { ...change, current_password: 1 }, { ...change, new_password: false },
      { ...change, new_password: "雪雪x" }, { ...change, new_password: original },
    ]) await post(first, 400, body);
    assert.ok(read() === before, "unexpected persistence change");

    // Start with fresh rate buckets, independent of validation order above.
    fixture = await fixture.restart();
    first = await bind(first, viewer);
    second = await bind(second, viewer);
    admin = await bind(admin, owner);
    // Two failed sign-ins plus three bad current passwords exhaust this login.
    for (let i = 0; i < 2; i++) await signIn(viewer, "wrong-password", 401);
    for (let i = 0; i < 3; i++) await post(first, 403, { ...change, current_password: "wrong-password" });
    await signIn(viewer, original, 429);
    await post(second, 429);
    // The five viewer attempts leave fifteen slots for this IP.
    for (let i = 0; i < 15; i++) await signIn("absent" + i + "@example.test", original, 401);
    await post(admin, 429);
    assert.ok(read() === before, "unexpected persistence change");

    fixture = await fixture.restart();
    await post(first, 401);
    admin = await bind(admin, owner);
    first = await bind(first, viewer);
    second = await bind(second, viewer);
    const blocker = join(fixture.dataDir, "state.json.tmp");
    mkdirSync(blocker);
    try {
      await post(first, 500);
      assert.ok(read() === before, "unexpected persistence change");
      await active(first, 2);
      await active(second, 2);
      await active(admin, 1);
    } finally { rmdirSync(blocker); }

    await post(first, 204);
    checkPublication(JSON.parse(before));
    await call("GET", "session", 401, first);
    await call("GET", "session", 401, second);
    await active(admin, 1);
    await signIn(viewer, original, 401);
    const fresh = await login(viewer, replacement);

    // Only the next process fails the mirror rename after state.json commits.
    const marker = join(fixture.dataDir, "fail-mirror");
    mkdirSync(marker);
    fixture = await fixture.restart();
    rmdirSync(marker);
    const current = await bind(fresh, viewer);
    const previous = JSON.parse(read());
    const result = await post(current, 503, { current_password: replacement, new_password: final });
    assert.equal(result.data.committed, true);
    checkPublication(previous);
    assert.ok(read("auth.json") === previous.auth, "unexpected persistence change");
    await call("GET", "session", 401, current);
    fixture = await fixture.restart();
    assert.equal(read("auth.json"), JSON.parse(read()).auth);
    await call("GET", "session", 401, current);
    await call("GET", "session", 401, second);
    await active(await bind(admin, owner), 1);
    await signIn(viewer, replacement, 401);
    await active(await login(viewer, final), 1);
  } finally { await stop(fixture); }
}

await disabled();
await enabled();
console.log("Workboard self-service password refusals, rate limits, revocation and recovery passed");
