// node sessions.mjs /absolute/generated/workboard /absolute/session_client
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import { isAbsolute, join } from "node:path";
import { createInterface } from "node:readline";
import { pathToFileURL } from "node:url";
import { start, stop } from "../tests/fixture.mjs";

const [, , root, binary] = process.argv;
assert.ok(isAbsolute(root) && isAbsolute(binary));
const { sourceDigest, projectionDigest } = await import(pathToFileURL(join(root, "schema.js")));
const fixture = await start(root);
const session = "/api/session", endpoint = session + "/all";
const fetchLocal = (path, options) => fetch(new URL(path, fixture.baseURL), {
  ...options, redirect: "error", signal: AbortSignal.timeout(10000),
});
async function csrf(cookie = "") {
  const response = await fetchLocal(session + "/csrf", { headers: { cookie } });
  assert.equal(response.status, 200);
  const seed = response.headers.get("set-cookie").split(";")[0];
  return { cookie: [cookie, seed].filter(Boolean).join("; "), "x-csrf-token": (await response.json()).token };
}
async function post(path, payload, expected) {
  const response = await fetchLocal(path, {
    method: "POST", headers: { ...await csrf(), "content-type": "application/json" },
    body: JSON.stringify(payload),
  });
  assert.equal(response.status, expected);
  await response.text();
  return response.headers;
}
async function discover(cookie, expected) {
  const response = await fetchLocal(session, { headers: { cookie } });
  assert.equal(response.status, expected);
  await response.text();
  return response.headers.get("x-semaprax-session");
}

let child;
try {
  const email = "owner@example.test", password = randomBytes(16).toString("hex");
  await post("/api/member", { email, password, active: true, viewer: false }, 201);
  const login = async () => {
    const headers = await post(session, { login: email, password }, 200);
    const cookie = headers.get("set-cookie").split(";")[0];
    const pin = await discover(cookie, 200);
    assert.ok(/^[a-f0-9]{64}$/.test(pin));
    return { cookie, pin };
  };
  const first = await login(), current = await login();
  assert.ok(first.pin !== current.pin);
  // A stale tab retains the first pin, but the browser sends the newer cookie.
  const sequence = [
    ["GET", first.pin, 401], ["DELETE", first.pin, 401],
    ["DELETE", current.pin, 403], // transport deliberately withholds CSRF once
    ["GET", current.pin, 200], ["GET", current.pin, 200],
    ["DELETE", current.pin, 204], ["GET", current.pin, 401],
  ];
  child = spawn(binary, [], { stdio: ["pipe", "pipe", "inherit"], env: {}, timeout: 30000 });
  const exit = once(child, "close");
  child.stdin.write(JSON.stringify([current.pin, first.pin]) + "\n");
  let index = 0;
  for await (const line of createInterface({ input: child.stdout })) {
    const [method, path, headers] = JSON.parse(line);
    const [verb, pin, status] = sequence[index++];
    assert.ok(method === verb && path === endpoint, "unexpected generated session request");
    // Never log a session binding, even on failure. Forward only the three
    // exact generated headers and the transport's own credentials.
    assert.ok(JSON.stringify(headers) === JSON.stringify([
      ["X-Semaprax-Source", sourceDigest], ["X-Semaprax-Projection", projectionDigest],
      ["X-Semaprax-Session", pin],
    ]), "unexpected generated session headers");
    const auth = method === "DELETE" && status !== 403 ? await csrf(current.cookie) : { cookie: current.cookie };
    const response = await fetchLocal(endpoint, { method, headers: { ...Object.fromEntries(headers), ...auth } });
    assert.equal(response.status, status);
    child.stdin.write(JSON.stringify([response.status, await response.text()]) + "\n");
  }
  assert.deepEqual(await exit, [0, null]);
  assert.equal(index, sequence.length);
  for (const { cookie } of [first, current]) assert.equal(await discover(cookie, 401), null);
  console.log("authenticated Workboard Rust session clients passed");
} finally {
  if (child && child.exitCode === null) child.kill();
  await stop(fixture);
}
