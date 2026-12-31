// node shared-upgrade.mjs OLD_WORKBOARD NEW_WORKBOARD
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { readFileSync, mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

assert.equal(process.argv.length, 4, "pass old and new generated Workboard directories");
const [oldSite, newSite] = process.argv.slice(2).map(dir => resolve(dir));
const scratch = mkdtempSync(join(tmpdir(), "semaprax-shared-upgrade-"));
const live = join(scratch, "live"), restored = join(scratch, "restored");
const backup = join(scratch, "backup"), latest = join(scratch, "latest");
const owner = { email: "owner@example.test", active: true, viewer: false, password: "workboard-passphrase" };
const task = { title: "First", points: 3, stage: "Open", review: "Open" };
const children = [];

function command(site, args, expected = 0, input = "") {
  const out = spawnSync(process.execPath, [join(site, "server.mjs"), "--shared-sqlite", ...args],
    { input, encoding: "utf8", timeout: 10000 });
  assert.ifError(out.error);
  assert.equal(out.status, expected, out.stderr);
  if (expected !== 0) { assert.equal(out.stdout, ""); return null; }
  return out.stdout;
}
function report(text) { return JSON.parse(text); }
function hex(value) { assert.match(value, /^[0-9a-f]{64}$/); return value; }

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

try {
  mkdirSync(live, { mode: 0o700 });
  mkdirSync(restored, { mode: 0o700 });
  command(oldSite, ["--init-account", "--data", live], 0, JSON.stringify(owner));
  let old = await start(oldSite, live);
  const session = await login(old);
  const create = await csrf(old, session, "task");
  assert.match(create.ticket, /^[0-9a-f]{112}$/);
  assert.equal((await request(old, "POST", "task/once", session,
    { csrf: create.token, ticket: create.ticket, body: task })).status, 201);
  const pending = await csrf(old, session, "task");
  assert.match(pending.ticket, /^[0-9a-f]{112}$/);

  const firstBackup = report(command(oldSite, ["--data", live, "--backup-to", backup]));
  const backupHash = hex(firstBackup.sha256);
  const exported = JSON.parse(readFileSync(join(backup, "state.json")));
  assert.deepEqual(JSON.parse(exported.state.auth).sessions, {});
  assert.equal(Object.hasOwn(exported.state, "tickets"), false);
  assert.equal(Object.hasOwn(exported, "secret"), false);
  assert.ok(!JSON.stringify(exported).includes(pending.ticket));
  command(oldSite, ["--restore-from", backup, "--expect-sha256", backupHash, "--data", restored]);
  let copy = await start(oldSite, restored);
  assert.equal((await request(copy, "GET", "session", session)).status, 401);
  const restoredSession = await login(copy);
  const restoredCsrf = await csrf(copy, restoredSession);
  assert.equal((await request(copy, "POST", "task/once", restoredSession,
    { csrf: restoredCsrf.token, ticket: pending.ticket, body: task })).status, 409);
  assert.equal((await request(copy, "GET", "task", restoredSession)).data.length, 1);
  await stop(copy);
  copy = await start(oldSite, restored);
  const copySession = await login(copy);
  assert.equal((await request(copy, "GET", "task", copySession)).data.length, 1);
  await stop(copy);

  const firstPlan = report(command(newSite, ["--plan-migration", backup, "--expect-migration-sha256", backupHash]));
  assert.equal(firstPlan.generation, firstBackup.generation);
  assert.equal(firstPlan.from_projection_digest, firstBackup.projection_digest);
  assert.deepEqual(firstPlan.enum_changes, [
    { name: "Stage", before: ["Open", "Done"], after: ["Open", "Done", "Archived"] },
  ]);
  const firstPlanHash = hex(firstPlan.plan_sha256);
  const editCsrf = await csrf(old, session);
  assert.equal((await request(old, "PUT", "task/1", session,
    { csrf: editCsrf.token, body: { ...task, title: "Updated after backup" } })).status, 200);
  command(newSite, ["--migrate-from", backup, "--expect-migration-sha256", backupHash,
    "--expect-plan", firstPlanHash, "--data", live], 1);
  assert.equal((await request(old, "GET", "task/1", session)).data.title, "Updated after backup");

  const secondBackup = report(command(oldSite, ["--data", live, "--backup-to", latest]));
  const latestHash = hex(secondBackup.sha256);
  assert.notEqual(latestHash, backupHash);
  const plan = report(command(newSite, ["--plan-migration", latest, "--expect-migration-sha256", latestHash]));
  command(newSite, ["--migrate-from", latest, "--expect-migration-sha256", latestHash,
    "--expect-plan", hex(plan.plan_sha256), "--data", live]);
  const after = join(scratch, "after");
  const receipt = report(command(newSite, ["--data", live, "--backup-to", after]));
  assert.equal(receipt.generation, secondBackup.generation + 1);
  const readState = dir => JSON.parse(readFileSync(join(dir, "state.json"))).state;
  const beforeState = readState(latest), afterState = readState(after);
  assert.ok(beforeState.audit.length > 0);
  assert.equal(afterState.audit, beforeState.audit);
  for (const key of ["next", "rows"])
    assert.deepEqual(JSON.parse(afterState.db)[key], JSON.parse(beforeState.db)[key]);
  const stale = await request(old, "GET", "session", session);
  assert.equal(stale.status, 503, "old process must not serve stale projection after cutover");
  const upgraded = await start(newSite, live);
  assert.equal((await request(upgraded, "GET", "session", session)).status, 401);
  const newSession = await login(upgraded);
  const newCsrf = await csrf(upgraded, newSession);
  assert.equal((await request(upgraded, "POST", "task/once", newSession,
    { csrf: newCsrf.token, ticket: pending.ticket, body: task })).status, 409);
  assert.equal((await request(upgraded, "GET", "task/1", newSession)).data.title, "Updated after backup");
  await stop(upgraded);
  const restarted = await start(newSite, live);
  const afterRestart = await login(restarted);
  const persisted = await request(restarted, "GET", "task", afterRestart);
  assert.equal(persisted.status, 200);
  assert.equal(persisted.data.length, 1);
  assert.equal(persisted.data[0].title, "Updated after backup");
  console.log("shared SQLite backup, restore, stale plan and cutover passed");
} finally {
  for (const server of children.reverse()) await stop(server);
  rmSync(scratch, { recursive: true, force: true });
}
