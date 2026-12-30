// node create-ticket.mjs WORKBOARD_ROOT
import assert from "node:assert/strict";
import { resolve } from "node:path";
import { start, stop } from "./tests/fixture.mjs";

assert.equal(process.argv.length, 3, "pass the generated Workboard directory");
const root = resolve(process.argv[2]);
const owner = { email: "owner@example.test", active: true, viewer: false, password: "workboard-passphrase" };
const viewer = { email: "viewer@example.test", active: true, viewer: true, password: owner.password };
const task = { title: "Ticket test", points: 3, stage: "Open", review: "Open" };
let fixture;

async function request(method, path, { cookie, pin, body, ticket, issue } = {}) {
  const headers = {};
  if (cookie) headers.cookie = cookie;
  if (pin) headers["x-semaprax-session"] = pin;
  if (ticket !== undefined) headers["x-semaprax-create-ticket"] = ticket;
  if (issue) headers["x-semaprax-create-for"] = issue;
  if (method !== "GET") {
    const seed = await request("GET", "session/csrf", { cookie });
    assert.equal(seed.status, 200);
    headers.cookie = [cookie, seed.cookie].filter(Boolean).join("; ");
    headers["x-csrf-token"] = seed.data.token;
  }
  if (body !== undefined) headers["content-type"] = "application/json";
  const response = await fetch(fixture.baseURL + "api/" + path, {
    method, headers, body: body === undefined ? undefined : JSON.stringify(body),
    redirect: "error", signal: AbortSignal.timeout(10000),
  });
  const text = await response.text();
  return { status: response.status, data: text ? JSON.parse(text) : null,
    cookie: response.headers.get("set-cookie")?.split(";")[0],
    pin: response.headers.get("x-semaprax-session"),
    ticket: response.headers.get("x-semaprax-create-ticket") };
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
  return seed.ticket;
}
async function post(session, key, body = task, path = "task/once") {
  return request("POST", path, { ...session, body, ticket: key });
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
  fixture = await start(root, undefined, { restartable: true, requireSessionPin: true });
  const setup = await discover();
  assert.equal((await request("POST", "member", { ...setup, body: owner })).status, 201);
  let first = await login(owner);
  assert.equal((await request("POST", "member", { ...first, body: viewer })).status, 201);
  let second = await login(owner);
  const readOnly = await login(viewer);
  const firstTicket = await ticket(first);
  assert.equal((await post(first, undefined)).status, 428);
  assert.equal((await post(first, firstTicket, task, "task")).status, 201);
  const baseline = await tasks(first);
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
  assert.equal((await post(first, validation)).status, 201);
  const shared = await ticket(first);
  const before = await tasks(first);
  const concurrent = await Promise.all([post(first, shared), post(first, shared)]);
  assert.deepEqual(concurrent.map(x => x.status).sort(), [201, 409]);
  rejected(concurrent.find(x => x.status === 409));
  assert.equal((await tasks(first)).length, before.length + 1);

  const stale = await ticket(first);
  fixture = await fixture.restart();
  first = await discover(first.cookie);
  second = await discover(second.cookie);
  const saved = await tasks(first);
  rejected(await post(first, stale));
  assert.deepEqual(await tasks(first), saved);
  assert.equal((await post(second, await ticket(second))).status, 201);
  console.log("Create tickets: reuse, isolation, validation and restart passed");
} finally { await stop(fixture); }
