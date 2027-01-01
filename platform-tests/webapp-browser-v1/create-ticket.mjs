// node create-ticket.mjs WORKBOARD_ROOT
import assert from "node:assert/strict";
import { existsSync, mkdirSync, readFileSync, rmdirSync } from "node:fs";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { start, stop } from "./tests/fixture.mjs";

assert.equal(process.argv.length, 3, "pass the generated Workboard directory");
const root = resolve(process.argv[2]);
const owner = { email: "owner@example.test", active: true, viewer: false, password: "workboard-passphrase" };
const viewer = { email: "viewer@example.test", active: true, viewer: true, password: owner.password };
const task = { title: "Ticket test", points: 3, stage: "Open", review: "Open" };
let fixture;
const { createTickets } = await import(pathToFileURL(join(root, "security.mjs")));
let clock = 0;
const pool = createTickets({ clock: () => clock, capacity: 1 });
const issue = () => pool.issue("task", "csrf");
const spend = token => pool.consume(token, "task", "csrf");
const older = issue();
clock = 5;
const newer = issue();
assert.equal(pool.valid(newer, "task", "different seed"), false);
assert.equal(pool.valid(newer, "other", "csrf"), false);
assert.equal(pool.valid(newer.slice(0, -1) + (newer.endsWith("0") ? "1" : "0"), "task", "csrf"), false);
const inspect = token => pool.committed(token, "task", "csrf");
assert.equal(inspect(newer), false);
const undo = spend(newer);
assert.equal(inspect(newer), true);
assert.equal(pool.committed(newer, "task", "another"), null);
assert.equal(pool.committed(newer, "other", "csrf"), null);
assert.equal(typeof undo, "function");
assert.equal(spend(older), "busy");
assert.equal(spend(newer), "rejected");
undo();
assert.equal(inspect(newer), false);
assert.equal(typeof spend(older), "function");
assert.equal(inspect(older), true);
clock = 900000;
assert.equal(inspect(older), null);
assert.equal(inspect(newer), false);
assert.equal(pool.valid(older, "task", "csrf"), false);
assert.equal(spend(newer), "busy");
clock = 900005;
assert.equal(inspect(newer), null);
assert.equal(spend(newer), "rejected");
assert.equal(typeof spend(issue()), "function");

// Enable a real mirror failure only after restart.
const fault = new URL("./tests/recovery-fault.mjs", import.meta.url);
const preload = new URL("data:text/javascript," + encodeURIComponent(`
  import { existsSync } from "node:fs";
  import { join } from "node:path";
  const data = process.argv[process.argv.indexOf("--data") + 1];
  if (existsSync(join(data, "state.json"))) await import(${JSON.stringify(fault.href)});
`));

async function request(method, path, { cookie, pin, body, ticket, issue, projection } = {}) {
  const headers = {};
  if (cookie) headers.cookie = cookie;
  if (projection) headers["x-semaprax-projection"] = projection;
  if (pin) headers["x-semaprax-session"] = pin;
  if (ticket !== undefined) headers["x-semaprax-create-ticket"] = ticket;
  if (issue) headers["x-semaprax-create-for"] = issue;
  if (method !== "GET") {
    const seed = await request("GET", "session/csrf", { cookie });
    assert.equal(seed.status, 200);
    headers.cookie = cookie?.includes("csrfSeed=") ? cookie : [cookie, seed.cookie].filter(Boolean).join("; ");
    headers["x-csrf-token"] = seed.data.token;
  }
  if (body !== undefined) headers["content-type"] = "application/json";
  const response = await fetch(fixture.baseURL + "api/" + path, {
    method, headers, body: body === undefined ? undefined : JSON.stringify(body),
    redirect: "error", signal: AbortSignal.timeout(10000),
  });
  if (method === "GET" && path.endsWith("/once")) {
    assert.equal(response.headers.get("cache-control"), "no-store");
    for (const name of ["set-cookie", "x-semaprax-create-ticket", "location", "x-csrf-token"])
      assert.equal(response.headers.has(name), false);
  }
  const text = await response.text();
  return { status: response.status, data: text ? JSON.parse(text) : null,
    cookie: response.headers.get("set-cookie")?.split(";")[0],
    pin: response.headers.get("x-semaprax-session"),
    ticket: response.headers.get("x-semaprax-create-ticket"),
    requireTicket: response.headers.get("x-semaprax-require-create-ticket") };
}

async function discover(cookie) {
  const current = await request("GET", "session", { cookie });
  assert.equal(current.status, 200);
  assert.match(current.pin, /^[0-9a-f]{64}$/);
  return { cookie, pin: current.pin };
}
async function login(account) {
  const result = await request("POST", "session", { body: { login: account.email, password: account.password } });
  assert.equal(result.status, 200);
  assert.ok(result.cookie);
  return discover(result.cookie);
}
async function ticket(session, entity = "task") {
  const seed = await request("GET", "session/csrf", { ...session, issue: entity });
  assert.equal(seed.status, 200);
  assert.equal(typeof seed.data.token, "string");
  assert.match(seed.ticket, /^[0-9a-f]{112}$/);
  if (!session.cookie?.includes("csrfSeed=")) session.cookie = [session.cookie, seed.cookie].filter(Boolean).join("; ");
  return seed.ticket;
}
async function post(session, key, body = task, path = "task/once") {
  return request("POST", path, { ...session, body, ticket: key });
}
function check(session, key, path = "task/once") {
  return request("GET", path, { ...session, ticket: key });
}
async function status(session, key, committed) {
  const result = await check(session, key);
  assert.equal(result.status, 200);
  assert.deepEqual(result.data, { committed });
}
function rejected(result) {
  assert.equal(result.status, 409);
  assert.deepEqual(result.data, { createTicketRejected: true });
}
async function tasks(session) {
  const result = await request("GET", "task", session);
  assert.equal(result.status, 200);
  return result.data;
}

try {
  fixture = await start(root, undefined, { restartable: true, requireSessionPin: true, preload });
  const setup = await discover();
  assert.equal((await request("GET", "task", setup)).requireTicket, null);
  assert.equal((await request("POST", "member", { ...setup, body: owner })).status, 201);
  let first = await login(owner);
  assert.equal((await request("POST", "member", { ...first, body: viewer })).status, 201);
  let second = await login(owner);
  const readOnly = await login(viewer);
  assert.equal((await request("POST", "task", { ...first, body: task })).status, 201);
  const firstTicket = await ticket(first);
  assert.equal((await post(first, undefined)).status, 428);
  assert.equal((await post(first, firstTicket, task, "task")).status, 201);
  const baseline = await tasks(first);
  await status(first, firstTicket, true);
  await status(first, firstTicket, true);
  rejected(await check(first, firstTicket, "member/once"));
  rejected(await check(first, "bad"));
  rejected(await check(first, firstTicket + ", " + firstTicket));
  rejected(await check({ ...first, cookie: first.cookie.split(";")[0] }, firstTicket));
  rejected(await check({ ...first, cookie: first.cookie + "; csrfSeed=bad" }, firstTicket));
  assert.equal((await check(first, undefined)).status, 428);
  assert.equal((await check(first, firstTicket, "task")).status, 400);
  assert.equal((await check(first, firstTicket, "task/once?q=1")).status, 400);
  assert.equal((await check({}, firstTicket)).status, 401);
  assert.equal((await check({ ...first, pin: second.pin }, firstTicket)).status, 401);
  assert.equal((await check({ ...first, projection: "wrong" }, firstTicket)).status, 412);
  assert.equal((await check(readOnly, firstTicket)).status, 403);
  rejected(await check(second, firstTicket));
  rejected(await post(first, firstTicket));
  rejected(await post(first, "not-a-ticket"));
  const wrongEntity = await ticket(first, "member");
  rejected(await post(first, wrongEntity));
  const isolated = await ticket(first);
  rejected(await post(second, isolated));
  assert.equal((await post(readOnly, isolated)).status, 403);
  assert.equal((await post({}, isolated)).status, 401);
  assert.deepEqual(await tasks(first), baseline);
  assert.equal((await post(first, isolated)).status, 201);

  const validation = await ticket(first);
  assert.equal((await post(first, validation, { title: "Missing points", stage: "Open", review: "Open" })).status, 400);
  await status(first, validation, false);
  assert.equal((await post(first, validation)).status, 201);
  await status(first, validation, true);
  const shared = await ticket(first);
  const before = await tasks(first);
  const concurrent = await Promise.all([post(first, shared), post(first, shared)]);
  assert.deepEqual(concurrent.map(x => x.status).sort(), [201, 409]);
  rejected(concurrent.find(x => x.status === 409));
  await status(first, shared, true);
  assert.equal((await tasks(first)).length, before.length + 1);

  const retry = await ticket(first);
  const state = () => readFileSync(join(fixture.dataDir, "state.json"), "utf8");
  const prior = state();
  const blocker = join(fixture.dataDir, "state.json.tmp");
  mkdirSync(blocker);
  try {
    assert.equal((await post(first, retry)).status, 500);
    await status(first, retry, false);
    assert.ok(state() === prior);
  } finally { rmdirSync(blocker); }
  assert.equal((await post(first, retry)).status, 201);
  rejected(await post(first, retry));

  const stale = await ticket(first);
  fixture = await fixture.restart();
  first = await discover(first.cookie);
  second = await discover(second.cookie);
  const saved = await tasks(first);
  rejected(await check(first, stale));
  rejected(await check(first, firstTicket));
  rejected(await post(first, stale));
  assert.deepEqual(await tasks(first), saved);
  const finalTicket = await ticket(second);
  const committed = await post(second, finalTicket);
  assert.equal(committed.status, 503);
  assert.equal(committed.data.committed, true);
  const after = state();
  await status(second, finalTicket, true);
  rejected(await post(second, finalTicket));
  assert.ok(state() === after && !after.includes(finalTicket));
  assert.equal((await tasks(second)).length, saved.length + 1);
  await stop(fixture);
  fixture = await start(root, undefined, { requireSessionPin: true, requireCreateTicket: true });
  const strictSetup = await discover();
  const statePath = join(fixture.dataDir, "state.json");
  const disk = () => existsSync(statePath) ? readFileSync(statePath, "utf8") : null;
  const empty = disk();
  assert.equal((await request("POST", "member", { ...strictSetup, body: owner })).status, 428);
  assert.equal(disk(), empty);
  const ownerTicket = await ticket(strictSetup, "member");
  assert.equal((await post(strictSetup, ownerTicket, owner, "member")).status, 201);
  assert.equal((await check(strictSetup, ownerTicket, "member/once")).status, 401);
  // Setup ended at publication, so authority is checked before replay.
  assert.equal((await post(strictSetup, ownerTicket, owner, "member")).status, 401);
  const strictOwner = await login(owner);
  const viewerTicket = await ticket(strictOwner, "member");
  assert.equal((await post(strictOwner, viewerTicket, viewer, "member/once")).status, 201);
  rejected(await post(strictOwner, viewerTicket, viewer, "member/once"));
  const strictViewer = await login(viewer);
  assert.equal((await request("GET", "task", strictOwner)).requireTicket, "1");
  const beforeMissing = disk();
  assert.equal((await request("POST", "task", { body: task })).status, 401);
  assert.equal((await request("POST", "task", { ...strictViewer, body: task })).status, 403);
  assert.equal((await request("POST", "task", { ...strictOwner, body: task })).status, 428);
  assert.equal((await request("POST", "task/once", { ...strictOwner, body: task })).status, 428);
  assert.equal((await request("POST", "member", { ...strictOwner, body: viewer })).status, 428);
  assert.equal(disk(), beforeMissing);
  let last;
  for (const path of ["task", "task/once"]) {
    const key = last = await ticket(strictOwner);
    const prior = disk();
    await status(strictOwner, key, false);
    assert.equal(disk(), prior);
    assert.equal((await post(strictOwner, key, task, path)).status, 201);
    rejected(await post(strictOwner, key, task, path));
    await status(strictOwner, key, true);
  }
  assert.equal((await tasks(strictOwner)).length, 2);
  const { password, ...account } = owner;
  assert.equal((await request("PUT", "member/1", {
    ...strictOwner, body: { ...account, viewer: true },
  })).status, 200);
  assert.equal((await check(strictOwner, last)).status, 403);
  console.log("Create tickets: status, reuse, isolation, validation, restart and strict policy passed");
} finally { await stop(fixture); }
