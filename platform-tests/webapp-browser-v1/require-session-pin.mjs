// node require-session-pin.mjs WORKBOARD_ROOT
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { start, stop } from "./tests/fixture.mjs";

assert.equal(process.argv.length, 3, "pass the generated Workboard directory");
const root = resolve(process.argv[2]);
const header = "x-semaprax-session";
const owner = { email: "owner@example.test", active: true, viewer: false, password: "workboard-passphrase" };
const task = { title: "Estimate", points: 3, stage: "Open", review: "Open" };
let fixture;

async function call(method, path, status, { cookie, pin, body, csrf = true } = {}) {
  const headers = cookie ? { cookie } : {};
  if (pin !== undefined) headers[header] = pin;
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
  assert.ok(!text.includes(owner.password));
  if (status === 204) assert.equal(text, "");
  if (status === 401 || status === 403 || (method === "DELETE" && pin)) {
    assert.ok(!response.headers.has("set-cookie"));
  }
  return {
    data: text && JSON.parse(text), pin: response.headers.get(header),
    cookie: response.headers.get("set-cookie")?.split(";")[0],
  };
}

function snapshot() {
  return ["state.json", "auth.json", "db.json", "audit.jsonl"].map(name => {
    const file = join(fixture.dataDir, name);
    return existsSync(file) ? readFileSync(file, "utf8") : null;
  });
}
async function discover(cookie) {
  const { data, pin } = await call("GET", "session", 200, { cookie });
  assert.ok(/^[a-f0-9]{64}$/.test(pin));
  if (cookie) assert.equal(data.email, owner.email);
  else assert.deepEqual(data, { setup: true });
  return { cookie, pin };
}
async function login() {
  const { cookie } = await call("POST", "session", 200, { body: { login: owner.email, password: owner.password } });
  assert.ok(cookie);
  return discover(cookie);
}
async function refusals(cookie, pins, path, body) {
  const before = snapshot();
  for (const pin of pins) {
    const stale = { cookie, pin };
    await call("GET", "task", 401, stale);
    await call("GET", "~dashboard", 401, stale);
    await call("POST", path, 401, { ...stale, body });
    await call("DELETE", "session", 401, stale);
  }
  // With both protections absent, CSRF is checked first.
  await call("POST", path, 403, { cookie, body, csrf: false });
  await call("DELETE", "session", 403, { cookie, csrf: false });
  const after = snapshot();
  assert.ok(before.every((bytes, i) => bytes === after[i]), "refusal changed persistent state");
}

try {
  fixture = await start(root, undefined, { requireSessionPin: true });
  const invalid = spawnSync(process.execPath, [join(root, "server.mjs"), "--require-session-pin",
    "--init-account", "--data", join(fixture.dataDir, "offline")], { input: "", timeout: 10000 });
  assert.equal(invalid.status, 2);
  assert.ok(!existsSync(join(fixture.dataDir, "offline")));
  const setup = await discover();
  await refusals(undefined, [undefined, "invalid", "0".repeat(64)], "member", owner);
  await call("GET", "task", 200, setup);
  await call("POST", "member", 201, { ...setup, body: owner });
  await call("GET", "task", 401, setup);
  await call("GET", "~ready", 204);
  const asset = await fetch(fixture.baseURL + "app.js", { redirect: "error", signal: AbortSignal.timeout(10000) });
  assert.equal(asset.status, 200);
  assert.ok((await asset.text()).length > 0);

  const first = await login(), second = await login();
  assert.ok(first.pin !== second.pin);
  await refusals(first.cookie, [undefined, setup.pin, second.pin], "task", task);
  await call("GET", "task", 401, { pin: first.pin });
  await call("GET", "~dashboard", 200, first);
  const created = await call("POST", "task", 201, { ...first, body: task });
  assert.equal(created.data.id, 1);
  await call("GET", "task/1", 401, { cookie: first.cookie });
  await call("DELETE", "session", 204, first);
  await call("GET", "session", 401, { cookie: first.cookie });
  await call("GET", "task/1", 401, first);
  assert.equal((await call("GET", "task/1", 200, second)).data.title, task.title);
  await call("DELETE", "session", 204, second);
} finally { await stop(fixture); }

// Existing HTTP clients can still omit pins without the serving flag.
fixture = await start(root);
try {
  await call("POST", "member", 201, { body: owner });
  const { cookie } = await login();
  await call("GET", "task", 200, { cookie });
  await call("POST", "task", 201, { cookie, body: task });
  await call("DELETE", "session", 204, { cookie });
  await call("GET", "session", 401, { cookie });
  console.log("Workboard required and optional session pins passed");
} finally { await stop(fixture); }
