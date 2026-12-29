// node workboard.mjs /absolute/generated/workboard /absolute/workboard-client /absolute/workboard.spx /absolute/other.spx /absolute/retitled
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { readFileSync } from "node:fs";
import { once } from "node:events";
import { isAbsolute } from "node:path";
import { createInterface } from "node:readline";
import { pathToFileURL } from "node:url";
import { start, stop } from "../tests/fixture.mjs";

const [, , root, binary, source, other, retitled] = process.argv;
assert.ok([root, binary, source, other, retitled].every(isAbsolute));
const sourceHeader = "X-Semaprax-Source";
const revision = (path) => "sha256:" + createHash("sha256").update(readFileSync(path)).digest("hex");
const current = revision(source), stale = revision(other);
assert.notEqual(current, stale);
const schema = (dir) => import(pathToFileURL(dir + "/schema.js"));
const live = await schema(root), previous = await schema(retitled);
assert.equal(live.sourceDigest, current);
assert.equal(previous.sourceDigest, current);
const active = live.projectionDigest, changed = previous.projectionDigest;
assert.notEqual(active, changed);
const fixture = await start(root);
const pin = "x-semaprax-session";
const rowHeader = "X-Semaprax-Row", guardHeader = "X-Semaprax-If-Row";
const fetchLocal = (path, options) => fetch(new URL(path, fixture.baseURL), {
  ...options, redirect: "error", signal: AbortSignal.timeout(10000),
});

// Only the Node transport holds credentials. Never forward a client-selected
// URL or headers. Each operation must match the next local route below.
async function call(auth, method, path, body, expected) {
  const headers = { ...auth };
  if (method !== "GET") {
    const csrf = await fetchLocal("/api/session/csrf", { headers: { cookie: auth.cookie || "" } });
    assert.equal(csrf.status, 200);
    assert.equal(csrf.headers.get(rowHeader), null);
    const seed = csrf.headers.get("set-cookie").split(";")[0];
    headers.cookie = [auth.cookie, seed].filter(Boolean).join("; ");
    headers["x-csrf-token"] = (await csrf.json()).token;
    headers["content-type"] = "application/json";
  }
  const response = await fetchLocal(path, { method, headers, body });
  assert.equal(response.status, expected, method + " " + path + " returned " + response.status);
  const digest = response.headers.get(rowHeader);
  if (method === "GET" && expected === 200 && /^\/api\/task\/[1-9]\d*$/.test(path)) {
    assert.match(digest, /^[0-9a-f]{64}$/);
  } else assert.equal(digest, null);
  return response;
}
async function account(admin, email, viewer) {
  const password = randomBytes(16).toString("hex");
  await (await call(admin, "POST", "/api/member",
    JSON.stringify({ email, active: true, viewer, password }), 201)).text();
  const login = await call({}, "POST", "/api/session", JSON.stringify({ login: email, password }), 200);
  const cookie = login.headers.get("set-cookie").split(";")[0];
  await login.text();
  const session = await call({ cookie }, "GET", "/api/session", null, 200);
  assert.equal((await session.json()).email, email);
  assert.match(session.headers.get(pin), /^[a-f0-9]{64}$/);
  return { cookie, [pin]: session.headers.get(pin) };
}

let child;
try {
  const owner = await account({}, "owner@example.test", false);
  const viewer = await account(owner, "viewer@example.test", true);
  const list = "/api/task", row = list + "/1", add = row + "/actions/add_points", done = row + "/actions/complete";
  const read = async (path) => (await call(owner, "GET", path, null, 200)).text();
  const snapshot = async (target) => [await read(target), await read(target + "/history")];
  const shared = list + "/6", guarded = shared + "/actions/add_points/guarded";
  const versions = new Map();
  const page = list + "/page?limit=1";
  const filters = "&q=snow%20%E9%9B%AA%26%2B%3F%23%25&filter.stage=Open&filter.review=Open";
  const narrow = filters.replace("&filter.stage=", "%204&filter.stage=");
  const reads = (suffix) => [
    ["GET", list + "?" + suffix.slice(1), 200, viewer],
    ["GET", list + "?format=csv" + suffix, 200, viewer],
  ];
  const sequence = [
    ["POST", list, 201], ["POST", add, 403, viewer],
    ["POST", add, 412, owner, undefined, stale], ["POST", add, 200],
    ["GET", list, 200], ["GET", row, 200], ["GET", row, 404, viewer], ["POST", done, 200], ["POST", done, 400],
    ["PUT", row, 200], ["DELETE", row, 204], ["GET", row, 404], ["GET", list, 200],
    ...[2, 3, 4, 5].map(() => ["POST", list, 201]),
    ["GET", "/api/~labels?entity=task", 200, viewer],
    ...reads(filters), ...reads(narrow),
    ["GET", list + "/window?page=2147483647" + filters + "&sort=points&dir=desc", 200, viewer],
    ["GET", list + "/window?page=1" + narrow, 200, viewer],
    ...reads("&filter.review=Done"),
    ["GET", page + filters, 200, viewer], ["DELETE", list + "/2", 204],
    ["GET", page + "&after=2" + filters, 200, viewer],
    ...[3, 4, 5].map((id) => ["DELETE", list + "/" + id, 204]),
    ["POST", list, 201], ["GET", shared, 200], ["GET", shared, 200],
    ["PUT", shared, 403, viewer, 2], ["PUT", shared, 200, owner, 2],
    ["PUT", shared, 412, owner, 2], ["DELETE", shared, 412, owner, 2],
    ["POST", guarded, 403, viewer, 2], ["POST", guarded, 412, owner, 2],
    ["GET", shared, 200], ["POST", guarded, 412, owner, 3, stale], ["POST", guarded, 200, owner, 3],
    ["GET", shared, 200],
    ["GET", shared, 200, owner, undefined, current, active],
    ["GET", shared, 412, owner, undefined, current, changed],
    ["GET", shared, 200, owner, undefined, current, active],
    ["PUT", shared, 412, owner, 7, current, changed],
    ["PUT", shared, 200, owner, 7, current, active],
    ["GET", shared, 200], ["DELETE", shared, 204, owner, 8], ["GET", shared, 404],
  ];
  child = spawn(binary, [], { stdio: ["pipe", "pipe", "inherit"], env: {}, timeout: 30000 });
  const exit = once(child, "close");
  let index = 0;
  for await (const line of createInterface({ input: child.stdout })) {
    const [method, path, body, headers] = JSON.parse(line);
    const [verb, endpoint, status, actor = owner, version, expected = current, projection] = sequence[index++];
    assert.deepEqual([method, path], [verb, endpoint]);
    if (method === "GET" || method === "DELETE") assert.equal(body, null);
    if (path === add) assert.equal(body, '{"input_amount":9007199254740993}');
    if (path === guarded) assert.equal(body, '{"input_amount":4}');
    if (path === done) assert.equal(body, "{}");
    const required = [[sourceHeader, expected]];
    if (projection !== undefined) required.push(["X-Semaprax-Projection", projection]);
    if (version !== undefined) {
      assert.ok(versions.has(version));
      required.push([guardHeader, versions.get(version)]);
    }
    // Validate the complete header list before forwarding the Rust values.
    assert.deepEqual(headers, required);
    const auth = { ...actor, ...Object.fromEntries(headers) };
    const denied = [400, 403, 412].includes(status);
    const target = endpoint === shared || endpoint === guarded ? shared : row;
    if (endpoint === guarded && status === 200) {
      // Only a valid guard can perform this exact, otherwise permitted action.
      const unchanged = await snapshot(shared);
      for (const extra of [{}, { [guardHeader]: "invalid" }]) {
        const refused = await call({ ...owner, [sourceHeader]: current, ...extra }, verb, endpoint, body, 412);
        assert.equal(refused.headers.get("X-Semaprax-Source-Mismatch"), null);
        await refused.text();
        assert.deepEqual(await snapshot(shared), unchanged);
      }
    }
    const before = denied && await snapshot(target);
    const response = await call(auth, verb, endpoint, body, status);
    const mismatch = response.headers.get("X-Semaprax-Source-Mismatch");
    assert.equal(mismatch, expected === stale || projection === changed ? "1" : null);
    const payload = Buffer.from(await response.arrayBuffer());
    const text = payload.toString("utf8");
    if (endpoint.startsWith(list + "?format=csv")) {
      assert.equal(response.headers.get("content-type"), "text/csv; charset=utf-8");
      assert.deepEqual(Buffer.from(text), payload);
    }
    const digest = response.headers.get(rowHeader);
    if (denied) assert.deepEqual(await snapshot(target), before);
    if (endpoint === shared && digest !== null) {
      const points = JSON.parse(text).points;
      if (versions.has(points)) assert.equal(digest, versions.get(points));
      versions.set(points, digest);
      if (points === 8) {
        const history = JSON.parse(await read(shared + "/history"));
        assert.equal(history.length, 4);
        assert.deepEqual(history.at(-1).changes, { points: [7, 8] });
      }
      if (points === 7) {
        assert.notEqual(digest, versions.get(3));
        const history = JSON.parse(await read(shared + "/history"));
        assert.deepEqual(history.map((e) => [e.action, e.by, e.changes]), [
          ["create", 1, { title: [null, "Shared"], points: [null, 2], stage: [null, "Open"], review: [null, "Open"] }],
          ["update", 1, { points: [2, 3] }],
          ["update", 1, { points: [3, 7] }],
        ]);
      }
      if (points === 3) {
        assert.notEqual(digest, versions.get(2));
        const history = JSON.parse(await read(shared + "/history"));
        assert.deepEqual(history.map((e) => [e.action, e.by]), [["create", 1], ["update", 1]]);
      }
    }
    if (method === "PUT" && endpoint === row) {
      const [stored, history] = await snapshot(row);
      assert.equal(stored, text);
      assert.match(stored, /"points":9007199254740995,/);
      assert.match(history, /"points":\[2,9007199254740995\]/);
      assert.deepEqual(JSON.parse(history).map((e) => [e.action, e.by]),
        [["create", 1], ["update", 1], ["update", 1], ["update", 1]]);
    }
    child.stdin.write(JSON.stringify([response.status, text, digest, mismatch]) + "\n");
  }
  assert.deepEqual(await exit, [0, null]);
  assert.equal(index, sequence.length);
  assert.equal(await read(list), "[]");
  console.log("authenticated Workboard Rust client passed");
} finally {
  if (child && child.exitCode === null) child.kill();
  await stop(fixture);
}
