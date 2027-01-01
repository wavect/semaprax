// node shared-store.mjs /absolute/path/to/generated/workboard
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { request as httpRequest } from "node:http";
import { mkdtempSync, rmSync, writeFileSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

assert.equal(process.argv.length, 3, "pass the generated Workboard directory");
const site = resolve(process.argv[2]);
const scratch = mkdtempSync(join(tmpdir(), "semaprax-shared-store-"));
const data = join(scratch, "data"), hook = join(scratch, "crash.mjs");
const armed = join(scratch, "armed"), hit = join(scratch, "committed");
const account = { email: "owner@example.test", active: true, viewer: false, password: "workboard-passphrase" };
const task = { title: "First", points: 3, stage: "Open", review: "Open" };
const children = [];

async function start(preload = false) {
  const args = [...(preload ? ["--import", pathToFileURL(hook).href] : []), join(site, "server.mjs"),
    "--data", data, "--host", "127.0.0.1", "--port", "0", "--shared-sqlite", "--require-create-ticket", "--require-session-pin"];
  const child = spawn(process.execPath, args, { stdio: ["ignore", "pipe", "pipe"] });
  const closed = once(child, "close");
  children.push({ child, closed });
  let output = "";
  const base = await new Promise((ok, fail) => {
    const timer = setTimeout(() => fail(new Error("server startup timed out")), 10000);
    child.once("error", error => { clearTimeout(timer); fail(error); });
    child.once("exit", code => { clearTimeout(timer); fail(new Error(`server exited before ready: ${code} ${output}`)); });
    const read = chunk => {
      output += chunk.toString();
      const match = /listening on (http:\/\/127\.0\.0\.1:\d+\/)/.exec(output);
      if (match) { clearTimeout(timer); ok(match[1]); }
    };
    child.stdout.on("data", read);
    child.stderr.on("data", read);
  });
  return { child, closed, base };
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
  if (options.ticket) headers["x-semaprax-create-ticket"] = options.ticket;
  if (options.issue) headers["x-semaprax-create-for"] = options.issue;
  if (options.csrf) headers["x-csrf-token"] = options.csrf;
  if (options.guard) headers["x-semaprax-if-row"] = options.guard;
  if (options.body !== undefined) headers["content-type"] = "application/json";
  const response = await fetch(new URL("api/" + path, server.base), {
    method, headers, body: options.body === undefined ? undefined : JSON.stringify(options.body),
    redirect: "error", signal: AbortSignal.timeout(10000),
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

try {
  // The initializer accepts only an existing private directory.
  const { mkdirSync } = await import("node:fs");
  mkdirSync(data, { mode: 0o700 });
  const init = spawnSync(process.execPath, [join(site, "server.mjs"), "--init-account", "--shared-sqlite", "--data", data],
    { input: JSON.stringify(account), encoding: "utf8", timeout: 10000 });
  assert.ifError(init.error);
  assert.equal(init.status, 0, init.stderr);
  // Only a test child is patched. It dies after the real SQL COMMIT returns,
  // before the HTTP handler can send its response.
  writeFileSync(hook, `
import { DatabaseSync } from "node:sqlite";
import { existsSync, writeFileSync } from "node:fs";
const prepare = DatabaseSync.prototype.prepare;
const exec = DatabaseSync.prototype.exec;
const updates = new WeakSet();
let installed = false, updated = false;
DatabaseSync.prototype.prepare = function(sql) {
  const statement = prepare.call(this, sql);
  if (sql.toUpperCase().includes("UPDATE SHARED_STATE SET GENERATION")) {
    updates.add(statement);
    if (!installed) {
      const proto = Object.getPrototypeOf(statement), run = proto.run;
      proto.run = function(...args) {
        const result = run.apply(this, args);
        if (updates.has(this) && Number(result.changes) === 1 && existsSync(${JSON.stringify(armed)})) updated = true;
        return result;
      };
      installed = true;
    }
  }
  return statement;
};
DatabaseSync.prototype.exec = function(sql) {
  const result = exec.call(this, sql);
  if (sql.trim().toUpperCase() === "COMMIT" && updated) {
    writeFileSync(${JSON.stringify(hit)}, "committed");
    process.kill(process.pid, "SIGKILL");
  }
  return result;
};
`);
  let first = await start(true), second = await start();
  const loginSession = {};
  const loginCsrf = await csrf(first, loginSession);
  const login = await request(first, "POST", "session", loginSession, {
    csrf: loginCsrf.token, body: { login: account.email, password: account.password },
  });
  assert.equal(login.status, 200);
  const sid = login.headers.get("set-cookie")?.split(";")[0];
  assert.ok(sid);
  const session = { cookie: sid };
  const current = await request(first, "GET", "session", session);
  assert.equal(current.status, 200);
  session.pin = current.headers.get("x-semaprax-session");
  assert.match(session.pin, /^[0-9a-f]{64}$/);
  const cross = await request(second, "GET", "session", session);
  assert.equal(cross.status, 200);

  const issued = await csrf(first, session, "task");
  assert.match(issued.ticket, /^[0-9a-f]{112}$/);
  const create = server => request(server, "POST", "task/once", session,
    { csrf: issued.token, ticket: issued.ticket, body: task });
  const results = await Promise.all([create(first), create(second)]);
  assert.deepEqual(results.map(result => result.status).sort(), [201, 409]);
  assert.deepEqual(results.find(result => result.status === 409).data, { createTicketRejected: true });
  const winner = results.find(result => result.status === 201);
  const id = winner.data.id;
  assert.equal(id, 1);
  const rows = await request(second, "GET", "task", session);
  assert.equal(rows.status, 200);
  assert.equal(rows.data.length, 1);
  const audit = await request(second, "GET", `task/${id}/history`, session);
  assert.equal(audit.status, 200);
  assert.equal(audit.data.length, 1);

  const row = await request(first, "GET", `task/${id}`, session);
  const guard = row.headers.get("x-semaprax-row");
  assert.ok(guard);
  const editCsrf = await csrf(first, session);
  const edit = (server, title) => request(server, "PUT", `task/${id}`, session,
    { csrf: editCsrf.token, guard, body: { ...task, title } });
  const edits = await Promise.all([edit(first, "From first"), edit(second, "From second")]);
  assert.equal(edits.filter(result => result.status === 200).length, 1);
  assert.ok([409, 412].includes(edits.find(result => result.status !== 200).status));
  const changed = await request(second, "GET", `task/${id}`, session);
  assert.equal(changed.status, 200);
  assert.ok(["From first", "From second"].includes(changed.data.title));
  assert.equal((await request(first, "GET", `task/${id}/history`, session)).data.length, 2);

  const crashTicket = await csrf(first, session, "task");
  assert.match(crashTicket.ticket, /^[0-9a-f]{112}$/);
  writeFileSync(armed, "1");
  await assert.rejects(request(first, "POST", "task/once", session,
    { csrf: crashTicket.token, ticket: crashTicket.ticket, body: { ...task, title: "Committed before crash" } }));
  const [exitCode, signal] = await first.closed;
  assert.equal(exitCode, null);
  assert.equal(signal, "SIGKILL");
  assert.ok(existsSync(hit), "fault must occur after SQL commit");
  rmSync(armed);
  first = await start();
  const lookup = await request(first, "GET", "task/once", session, { ticket: crashTicket.ticket });
  assert.equal(lookup.status, 200);
  assert.deepEqual(lookup.data, { committed: true });
  const after = await request(second, "GET", "task", session);
  assert.equal(after.data.length, 2);
  const crashRow = after.data.find(row => row.title === "Committed before crash");
  assert.ok(crashRow);
  const crashHistory = await request(first, "GET", `task/${crashRow.id}/history`, session);
  assert.equal(crashHistory.data.length, 1);
  assert.equal((await request(second, "POST", "task/once", session,
    { csrf: crashTicket.token, ticket: crashTicket.ticket, body: task })).status, 409);

  // Hold a create open on the second process. Wait for the HTTP
  // continue response before revocation so the headers have arrived.
  const pending = await csrf(second, session, "task");
  const body = JSON.stringify({ ...task, title: "Revoked before body finished" });
  const slow = httpRequest(new URL("api/task/once", second.base), {
    method: "POST", signal: AbortSignal.timeout(10000), headers: {
      "cookie": session.cookie, "x-semaprax-session": session.pin,
      "x-semaprax-create-ticket": pending.ticket, "x-csrf-token": pending.token,
      "expect": "100-continue", "content-type": "application/json", "content-length": Buffer.byteLength(body),
    },
  });
  const ready = once(slow, "continue");
  const reply = once(slow, "response");
  slow.flushHeaders();
  await ready;
  slow.write(body.slice(0, 1));
  const logoutCsrf = await csrf(first, session);
  assert.equal((await request(first, "DELETE", "session", session, { csrf: logoutCsrf.token })).status, 204);
  slow.end(body.slice(1));
  const [refused] = await reply;
  refused.resume();
  assert.equal(refused.statusCode, 401);
  assert.equal((await request(second, "GET", "session", session)).status, 401);
  console.log("shared SQLite races, committed crash lookup and revocation passed");
} finally {
  for (const child of children.reverse()) await stop(child);
  rmSync(scratch, { recursive: true, force: true });
}
