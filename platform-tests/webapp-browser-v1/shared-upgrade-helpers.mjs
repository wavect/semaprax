// HTTP and process fixtures shared by the current and prototype upgrade checks.
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { join } from "node:path";

const owner = { email: "owner@example.test", active: true, viewer: false, password: "workboard-passphrase" };
const task = { title: "First", points: 3, stage: "Open", review: "Open" };
const children = [];

function command(program, args, expected = 0, input = "") {
  const out = spawnSync(process.execPath, [program, ...args], { input, encoding: "utf8", timeout: 10000 });
  assert.ifError(out.error);
  assert.equal(out.status, expected, out.stderr);
  if (expected !== 0) { assert.equal(out.stdout, ""); return null; }
  return out.stdout;
}
function siteCommand(site, args, expected = 0, input = "") {
  return command(join(site, "server.mjs"), ["--shared-sqlite", ...args], expected, input);
}
async function start(site, data) {
  const child = spawn(process.execPath, [join(site, "server.mjs"), "--shared-sqlite", "--data", data,
    "--host", "127.0.0.1", "--port", "0", "--require-create-ticket", "--require-session-pin"],
    { stdio: ["ignore", "pipe", "pipe"] });
  const closed = once(child, "close");
  const server = { child, closed };
  children.push(server);
  let output = "";
  server.base = await new Promise((ok, fail) => {
    const timer = setTimeout(() => fail(new Error("server startup timed out")), 10000);
    child.once("error", error => { clearTimeout(timer); fail(error); });
    child.once("exit", code => { clearTimeout(timer); fail(new Error(`server exited before ready: ${code}`)); });
    const read = chunk => {
      output += chunk.toString();
      const match = /listening on (http:\/\/127\.0\.0\.1:\d+\/)/.exec(output);
      if (match) { clearTimeout(timer); ok(match[1]); }
    };
    child.stdout.on("data", read);
    child.stderr.on("data", read);
  });
  return server;
}
async function stop(server) {
  if (server && server.child.exitCode === null && server.child.signalCode === null) {
    server.child.kill("SIGTERM");
    const timer = setTimeout(() => server.child.kill("SIGKILL"), 3000);
    try { await server.closed; } finally { clearTimeout(timer); }
  }
}
async function request(server, method, path, session = {}, options = {}) {
  const headers = {};
  if (session.cookie) headers.cookie = session.cookie;
  if (session.pin) headers["x-semaprax-session"] = session.pin;
  if (options.csrf) headers["x-csrf-token"] = options.csrf;
  if (options.issue) headers["x-semaprax-create-for"] = options.issue;
  if (options.ticket) headers["x-semaprax-create-ticket"] = options.ticket;
  if (options.body !== undefined) headers["content-type"] = "application/json";
  const response = await fetch(new URL("api/" + path, server.base), {
    method, headers, body: options.body === undefined ? undefined : JSON.stringify(options.body),
    signal: AbortSignal.timeout(10000), redirect: "error",
  });
  const text = await response.text();
  return { status: response.status, data: text ? JSON.parse(text) : null, headers: response.headers };
}
async function csrf(server, session = {}, issue) {
  const response = await request(server, "GET", "session/csrf", session, { issue });
  assert.equal(response.status, 200);
  const seed = response.headers.get("set-cookie")?.split(";")[0];
  if (seed && !session.cookie?.includes("csrfSeed=")) session.cookie = [session.cookie, seed].filter(Boolean).join("; ");
  return { token: response.data.token, ticket: response.headers.get("x-semaprax-create-ticket") };
}
async function login(server) {
  const prior = {}, seed = await csrf(server, prior);
  const response = await request(server, "POST", "session", prior,
    { csrf: seed.token, body: { login: owner.email, password: owner.password } });
  assert.equal(response.status, 200);
  const session = { cookie: response.headers.get("set-cookie")?.split(";")[0] };
  assert.ok(session.cookie);
  const current = await request(server, "GET", "session", session);
  assert.equal(current.status, 200);
  session.pin = current.headers.get("x-semaprax-session");
  assert.match(session.pin, /^[0-9a-f]{64}$/);
  return session;
}

export { owner, task, children, command, siteCommand, start, stop, request, csrf, login };
