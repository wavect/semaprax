// node verified.mjs /path/to/generated/verified (Node.js 22+)
import assert from "node:assert/strict";
import { generateKeyPairSync, sign } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";

assert.equal(process.argv.length, 3);
const root = resolve(process.argv[2]);
const { projectionDigest } = await import(pathToFileURL(join(root, "schema.js")));
const issuer = "https://private-issuer.example", audience = "private-support", subject = "private-agent";
const tokenType = "semaprax-id+jwt";
const keys = [generateKeyPairSync("ed25519"), generateKeyPairSync("ed25519")];
const owner = "owner@example.test", agent = "agent@example.test", viewer = "viewer@example.test";
const accounts = [
  { subject, account: "2", login: agent },
  { subject: "private-reader", account: "3", login: viewer },
  { subject: "private-mismatch", account: "1", login: "old-owner@example.test" },
];
const verifier = generation => ({
  name: "desk", issuer, audience, tokenType, generation, validUntil: 180, accounts,
  keys: [{ id: "a", publicKey: keys[generation - 1].publicKey.export({ format: "jwk" }).x }],
});
const encode = data => Buffer.from(JSON.stringify(data)).toString("base64url");
function bearer(claims = {}, index = 0, header = {}) {
  const h = encode({ alg: "Ed25519", typ: tokenType, kid: "a", ...header });
  const c = encode({ iss: issuer, aud: audience, sub: subject, iat: 80, nbf: 100, exp: 200, ...claims });
  const input = h + "." + c;
  return "Bearer " + input + "." + sign(null, Buffer.from(input), keys[index].privateKey).toString("base64url");
}
function checkLeaks(text) {
  for (const value of [password, issuer, audience, ...accounts.map(a => a.subject), "private-outage-marker", "eyJhbGci"]) {
    assert.ok(!text.includes(value), "identity data leaked");
  }
}

const dir = mkdtempSync(join(tmpdir(), "verified-"));
const preload = new URL("./verified-host.mjs", import.meta.url);
preload.searchParams.set("dir", pathToFileURL(dir + "/").href);
const write = (file, value) => writeFileSync(join(dir, file), JSON.stringify(value));
const clock = (generation, now = 100) => write("clock.json", { generation, now });
const configure = (verifiers, projection = projectionDigest) => write("snapshot.json", { projection, verifiers });
const script = join(root, "server.mjs"), dataDir = join(dir, "data");
const serve = [script, "--data", dataDir, "--host", "127.0.0.1", "--port", "0", "--require-row-guards"];
const operator = ["--import", preload.href];
function run(args, input, diagnostic) {
  const result = spawnSync(process.execPath, args, { input, encoding: "utf8", timeout: 10000 });
  assert.ifError(result.error);
  assert.equal(result.signal, null);
  const output = result.stdout + result.stderr;
  checkLeaks(output);
  assert.doesNotMatch(output, /listening on/);
  if (diagnostic) assert.match(output, diagnostic);
  return result.status;
}
let fixture;
async function start(extra = []) {
  const child = spawn(process.execPath, [...operator, ...serve, ...extra], { stdio: ["ignore", "pipe", "pipe", "ipc"] });
  let logs = "";
  const closed = once(child, "close");
  fixture = { child, closed, output: () => logs };
  fixture.baseURL = await new Promise((ok, fail) => {
    const timer = setTimeout(() => fail(Error("server startup timed out")), 10000);
    closed.then(() => {
      clearTimeout(timer);
      fail(Error("server exited before startup"));
    }, fail);
    child.stderr.on("data", chunk => logs += chunk);
    child.stdout.on("data", chunk => {
      logs += chunk;
      const match = /listening on (http:\/\/127\.0\.0\.1:\d+\/)/.exec(logs);
      if (match) { clearTimeout(timer); ok(match[1]); }
    });
  });
}
async function stop() {
  if (!fixture) return;
  const { child, closed, output } = fixture;
  fixture = undefined;
  if (child.connected) child.send("semaprax.webapp.stop.v1");
  const timer = setTimeout(() => child.kill("SIGKILL"), 5000);
  try { assert.deepEqual(await closed, [0, null]); }
  finally { clearTimeout(timer); checkLeaks(output()); }
}
const snapshot = () => ["state.json", "audit.jsonl"].map(file => readFileSync(join(dataDir, file)));
async function call(path, status, headers = {}, body, method = body ? "POST" : "GET") {
  const before = status >= 400 && snapshot();
  const response = await fetch(new URL(path, fixture.baseURL), {
    method, headers: body ? { "content-type": "application/json", ...headers } : headers,
    body: JSON.stringify(body), redirect: "error", signal: AbortSignal.timeout(10000),
  });
  const text = await response.text();
  checkLeaks(text + JSON.stringify([...response.headers]));
  assert.equal(response.status, status, method + " " + path);
  const cookie = response.headers.get("set-cookie")?.split(";")[0];
  if (path.startsWith("tasks/")) assert.equal(cookie, undefined);
  if (before) snapshot().forEach((bytes, i) => assert.ok(bytes.equals(before[i]), path + " changed storage"));
  return { cookie, tag: response.headers.get("x-semaprax-row"), data: text && JSON.parse(text) };
}
let sid;
async function session(path, status, body, method, headers = {}) {
  const seed = await call("api/session/csrf", 200, sid ? { cookie: sid } : {});
  return call(path, status, {
    cookie: [sid, seed.cookie].filter(Boolean).join("; "), "x-csrf-token": seed.data.token, ...headers,
  }, body, method);
}
const password = "verified-local-password";
const member = (email, viewer = false) => ({ email, password, active: true, viewer });
const amount = { input_amount: 2 }, action = "tasks/1/add";
const guard = tag => ({ "x-semaprax-if-row": tag });
const good = bearer(), rotated = bearer({}, 1), reader = bearer({ sub: "private-reader" });
try {
  clock(1);
  assert.equal(run([script, "--init-account", "--data", dataDir], JSON.stringify(member(owner))), 0);
  assert.notEqual(run(serve), 0);
  configure([verifier(1)], "sha256:" + "0".repeat(64));
  assert.notEqual(run([...operator, ...serve]), 0);
  configure([verifier(1), verifier(1)]);
  assert.notEqual(run([...operator, ...serve]), 0);
  configure([verifier(1)]);
  assert.notEqual(run([...operator, ...serve, "--setup"]), 0);
  await start();
  sid = (await session("api/session", 200, { login: owner, password })).cookie;
  assert.ok(sid);
  await session("api/member", 201, member(agent));
  await session("api/member", 201, member(viewer, true));
  await session("api/article", 201, { title: "Session", visible: true });
  await session("api/task", 201, { title: "Work", points: 1 });
  await session("api/task", 201, { title: "Hidden", points: 9 });
  const browser = { cookie: sid };
  const initial = await call("api/task/1", 200, browser);
  const read = await call("tasks/1", 200, { authorization: good });
  assert.deepEqual(read.data, { title: "Work" });
  assert.match(read.tag, /^[0-9a-f]{64}$/);
  assert.notEqual(initial.tag, read.tag);
  assert.equal((await call("tasks/1", 200, { authorization: reader })).tag, null);
  await call(action, 412, { authorization: good, ...guard(initial.tag) }, amount);
  const guarded = { authorization: good, ...guard(read.tag) };
  await call("articles/1", 401, { authorization: good });
  await call("articles/1", 200, browser);
  await call("tasks/1", 401, browser);
  await call("tasks/2", 404, { authorization: reader });
  await call("api/task/1", 403, { ...browser, ...guard(read.tag) }, initial.data, "PUT");
  await call(action, 401, guard(read.tag), amount);
  await session(action, 401, amount, "POST", guarded);
  for (const authorization of [
    "Basic x", rotated, bearer({ iss: "https://other.example" }), bearer({ aud: "other" }),
    bearer({ exp: 100 }), bearer({ sub: "unknown" }), bearer({ sub: "private-mismatch" }),
    bearer({}, 0, { typ: "other+jwt" }), bearer({}, 0, { kid: "unknown" }),
  ]) await call(action, 401, { ...guarded, authorization }, amount);
  await call(action, 403, { ...guarded, authorization: reader }, amount);
  await call(action, 400, guarded, { ...amount, me: 1 });
  await call(action, 412, { ...guarded, "x-semaprax-projection": "sha256:" + "0".repeat(64) }, amount);
  await call(action, 428, { authorization: good }, amount);
  write("clock.json", { generation: 1, now: 100, outageAfterRead: true });
  await call(action, 503, guarded, amount);
  clock(1);
  assert.equal((await call(action, 200, guarded, amount)).data.points, 3);
  await call(action, 412, guarded, amount);
  const next = { authorization: good, ...guard((await call("tasks/1", 200, { authorization: good })).tag) };
  clock(null);
  await call(action, 503, next, amount);
  await call("articles/1", 200, browser);
  clock(1, 180);
  await call(action, 503, next, amount);
  clock(2);
  await call(action, 503, next, amount);
  configure([verifier(2)]);
  await stop();
  await start();
  sid = undefined;
  sid = (await session("api/session", 200, { login: owner, password })).cookie;
  browser.cookie = sid;
  await call(action, 401, next, amount);
  const fresh = await call("tasks/1", 200, { authorization: rotated });
  const current = { authorization: rotated, ...guard(fresh.tag) };
  await call(action, 412, { ...next, authorization: rotated }, amount);
  assert.equal((await call(action, 200, current, amount)).data.points, 5);
  const saved = await call("api/task/1", 200, browser);
  assert.equal(saved.data.points, 5);
  const account = await call("api/member/2", 200, browser);
  const last = await call("tasks/1", 200, { authorization: rotated });
  await session("api/member/2", 200, { ...member(agent), active: false }, "PUT", guard(account.tag));
  await call(action, 401, { authorization: rotated, ...guard(last.tag) }, amount);
  assert.equal((await call("api/task/1", 200, browser)).data.points, 5);
  snapshot().forEach(bytes => checkLeaks(bytes.toString()));

  // Re-enable the existing agent through the normal server, then restart the
  // same initialized store as a listener dedicated to verified integrations.
  const disabled = await call("api/member/2", 200, browser);
  await session("api/member/2", 200, member(agent), "PUT", guard(disabled.tag));
  const browserCookie = sid;
  await stop();
  const verifiedOnly = "--verified-routes-only";
  assert.equal(run([...serve, verifiedOnly], undefined, /identity host mismatch/), 2);
  const empty = [...operator, script, "--data", join(dir, "missing"), "--host", "127.0.0.1", "--port", "0", verifiedOnly];
  assert.equal(run(empty, undefined, /requires an initialized account store/), 2);
  for (const option of ["--setup", "--migrate", "--init-account", "--self-test", "--pin-assets"]) {
    assert.equal(run([...operator, ...serve, verifiedOnly, option], undefined, /usage: node server/), 2, option);
  }
  await start([verifiedOnly, "--require-projection"]);
  const pin = { "x-semaprax-projection": projectionDigest };
  const auth = { ...pin, authorization: rotated };
  const rotatedReader = { ...pin, authorization: bearer({ sub: "private-reader" }, 1) };
  await call("tasks/1", 412, { authorization: rotated });
  await call("tasks/1", 401, { ...pin, authorization: good });
  await call("tasks/2", 404, rotatedReader);
  const isolated = await call("tasks/1", 200, auth);
  assert.deepEqual(isolated.data, { title: "Work" });
  assert.match(isolated.tag, /^[0-9a-f]{64}$/);
  await call("tasks/1", 401, { ...pin, cookie: browserCookie });
  await call("tasks/1", 401, { ...auth, cookie: browserCookie });
  await call(action, 403, { ...rotatedReader, ...guard(isolated.tag) }, amount);
  await call(action, 428, auth, amount);
  await call(action, 412, { ...auth, ...guard(isolated.tag), "x-semaprax-projection": "sha256:" + "0".repeat(64) }, amount);
  const isolatedGuard = { ...auth, ...guard(isolated.tag) };
  assert.equal((await call(action, 200, isolatedGuard, amount)).data.points, 7);
  await call(action, 412, isolatedGuard, amount);

  // Do not decode or fall through to browser, session, generic API, or
  // static routes, even when both previously valid credentials are present.
  for (const path of [
    "", "index.html", "app.js", "api/task/1", "api/session", "api/session/csrf", "articles/1",
    "api/~ready/", "api/~ready?q", "api//~ready", "~ready", "api/%7Eready",
    "tasks/1/", "tasks/1?q", "tasks/01", "tasks/%31", "tasks//1",
  ]) {
    const before = snapshot();
    const response = await fetch(new URL(path, fixture.baseURL), {
      headers: { ...auth, cookie: browserCookie }, redirect: "error", signal: AbortSignal.timeout(10000),
    });
    const text = await response.text();
    checkLeaks(text + JSON.stringify([...response.headers]));
    assert.equal(response.status, 404, path);
    assert.equal(response.headers.get("set-cookie"), null, path);
    snapshot().forEach((bytes, i) => assert.ok(bytes.equals(before[i]), path + " changed storage"));
  }
  for (const method of ["GET", "HEAD"]) {
    const response = await fetch(new URL("api/~ready", fixture.baseURL), { method, signal: AbortSignal.timeout(10000) });
    assert.equal(response.status, 204, method);
    assert.equal(response.headers.get("set-cookie"), null);
  }
  await call("api/~ready", 412, { "x-semaprax-projection": "stale" });
  await call("api/~ready", 405, {}, undefined, "POST");
  const unsupported = await fetch(new URL("tasks/1", fixture.baseURL), { method: "DELETE", headers: auth, signal: AbortSignal.timeout(10000) });
  assert.equal(unsupported.status, 405);
  assert.equal(unsupported.headers.get("allow"), "GET");
  assert.equal(unsupported.headers.get("set-cookie"), null);
  console.log("Verified Web routes passed with local storage and independently signed tokens.");
} finally {
  try { await stop(); }
  finally { rmSync(dir, { recursive: true, force: true }); }
}
