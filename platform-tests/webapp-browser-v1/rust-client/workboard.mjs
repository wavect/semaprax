// node workboard.mjs /absolute/generated/workboard /absolute/workboard-client
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import { isAbsolute } from "node:path";
import { createInterface } from "node:readline";
import { start, stop } from "../tests/fixture.mjs";

const [, , root, binary] = process.argv;
assert.ok(isAbsolute(root) && isAbsolute(binary));
const fixture = await start(root);
const pin = "x-semaprax-session";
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
    const seed = csrf.headers.get("set-cookie").split(";")[0];
    headers.cookie = [auth.cookie, seed].filter(Boolean).join("; ");
    headers["x-csrf-token"] = (await csrf.json()).token;
    headers["content-type"] = "application/json";
  }
  const response = await fetchLocal(path, { method, headers, body });
  assert.equal(response.status, expected, method + " " + path + " returned " + response.status);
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
  const snapshot = async () => [await read(row), await read(row + "/history")];
  const page = list + "/page?limit=1";
  const filters = "&q=snow%20%E9%9B%AA%26%2B%3F%23%25&filter.stage=Open&filter.review=Open";
  const sequence = [
    ["POST", list, 201], ["POST", add, 403, viewer], ["POST", add, 200],
    ["GET", list, 200], ["GET", row, 200], ["POST", done, 200], ["POST", done, 400],
    ["PUT", row, 200], ["DELETE", row, 204], ["GET", row, 404], ["GET", list, 200],
    ...[2, 3, 4, 5].map(() => ["POST", list, 201]),
    ["GET", page + filters, 200, viewer], ["DELETE", list + "/2", 204],
    ["GET", page + "&after=2" + filters, 200, viewer],
    ...[3, 4, 5].map((id) => ["DELETE", list + "/" + id, 204]),
  ];
  child = spawn(binary, [], { stdio: ["pipe", "pipe", "inherit"], env: {}, timeout: 30000 });
  const exit = once(child, "close");
  let index = 0;
  for await (const line of createInterface({ input: child.stdout })) {
    const [method, path, body] = JSON.parse(line);
    const [verb, endpoint, status, actor = owner] = sequence[index++];
    assert.deepEqual([method, path], [verb, endpoint]);
    if (method === "GET" || method === "DELETE") assert.equal(body, null);
    if (path === add) assert.equal(body, '{"input_amount":9007199254740993}');
    if (path === done) assert.equal(body, "{}");
    const denied = status === 403 || status === 400;
    const before = denied && await snapshot();
    const response = await call(actor, verb, endpoint, body, status);
    const text = await response.text();
    if (denied) assert.deepEqual(await snapshot(), before);
    if (method === "PUT") {
      const [stored, history] = await snapshot();
      assert.equal(stored, text);
      assert.match(stored, /"points":9007199254740995,/);
      assert.match(history, /"points":\[2,9007199254740995\]/);
      assert.deepEqual(JSON.parse(history).map((e) => [e.action, e.by]),
        [["create", 1], ["update", 1], ["update", 1], ["update", 1]]);
    }
    child.stdin.write(JSON.stringify([response.status, text]) + "\n");
  }
  assert.deepEqual(await exit, [0, null]);
  assert.equal(index, sequence.length);
  assert.equal(await read(list), "[]");
  console.log("authenticated Workboard Rust client passed");
} finally {
  if (child && child.exitCode === null) child.kill();
  await stop(fixture);
}
