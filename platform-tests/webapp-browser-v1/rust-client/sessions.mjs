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
let fixture = await start(root, undefined, { restartable: true, selfServicePassword: true, requireSessionPin: true, requireProjection: true, requireCreateTicket: true });
const session = "/api/session", endpoint = session + "/all";
const fetchLocal = (path, options) => fetch(new URL(path, fixture.baseURL), {
  ...options, redirect: "error", signal: AbortSignal.timeout(10000),
});
async function csrf(cookie = "", createFor, pin) {
  const headers = { cookie, "X-Semaprax-Projection": projectionDigest };
  if (createFor) headers["X-Semaprax-Create-For"] = createFor;
  if (pin) headers["X-Semaprax-Session"] = pin;
  const response = await fetchLocal(session + "/csrf", { headers });
  assert.equal(response.status, 200);
  const seed = response.headers.get("set-cookie").split(";")[0];
  const result = { cookie: [cookie, seed].filter(Boolean).join("; "), "x-csrf-token": (await response.json()).token };
  if (createFor) {
    result["X-Semaprax-Create-Ticket"] = response.headers.get("x-semaprax-create-ticket");
    assert.match(result["X-Semaprax-Create-Ticket"], /^[a-f0-9]{112}$/);
  }
  return result;
}
async function post(path, payload, expected, extra = {}) {
  const createFor = path === "/api/task" ? "task" : path === "/api/member" ? "member" : undefined;
  const response = await fetchLocal(path, {
    method: "POST", headers: { ...await csrf("", createFor, extra["X-Semaprax-Session"]), ...extra, "X-Semaprax-Projection": projectionDigest, "content-type": "application/json" },
    body: JSON.stringify(payload),
  });
  assert.equal(response.status, expected);
  await response.text();
  return response.headers;
}
async function discover(cookie, expected) {
  const response = await fetchLocal(session, { headers: { cookie, "X-Semaprax-Projection": projectionDigest } });
  assert.equal(response.status, expected);
  await response.text();
  return response.headers.get("x-semaprax-session");
}

let child;
try {
  const missingProjection = await fetchLocal(session);
  assert.equal(missingProjection.status, 412);
  assert.equal(missingProjection.headers.get("x-semaprax-source-mismatch"), "1");
  await missingProjection.text();
  const email = "owner@example.test", password = randomBytes(16).toString("hex");
  const setup = { "X-Semaprax-Session": await discover("", 200) };
  assert.ok(/^[a-f0-9]{64}$/.test(setup["X-Semaprax-Session"]));
  await post("/api/task", { title: "Estimate", points: 2, stage: "Open", review: "Open" }, 201, setup);
  await post("/api/member", { email, password, active: true, viewer: false }, 201, setup);
  const login = async (credential = password) => {
    const headers = await post(session, { login: email, password: credential }, 200);
    const cookie = headers.get("set-cookie").split(";")[0];
    const pin = await discover(cookie, 200);
    assert.ok(/^[a-f0-9]{64}$/.test(pin));
    return { cookie, pin };
  };
  const first = await login(), current = await login();
  assert.ok(first.pin !== current.pin);
  const unbound = await fetchLocal("/api/task", { headers: { cookie: current.cookie, "X-Semaprax-Projection": projectionDigest } });
  assert.equal(unbound.status, 401);
  await unbound.text();
  // A stale tab retains the first pin, but the browser sends the newer cookie.
  const sequence = [
    ["GET", first.pin, 401, "/api/task"], ["GET", current.pin, 200, "/api/task"],
    ["GET", first.pin, 401], ["DELETE", first.pin, 401],
    ["DELETE", current.pin, 403], // transport deliberately withholds CSRF once
    ["GET", current.pin, 200], ["GET", current.pin, 200],
    ["DELETE", current.pin, 204, session + "/others"], ["GET", current.pin, 200],
    ["DELETE", current.pin, 204], ["GET", current.pin, 401],
  ];
  child = spawn(binary, [], { stdio: ["pipe", "pipe", "inherit"], env: {}, timeout: 30000 });
  const exit = once(child, "close");
  child.stdin.write(JSON.stringify([current.pin, first.pin]) + "\n");
  const replacement = randomBytes(16).toString("hex") + '雪"\\';
  let index = 0, active = current;
  for await (const line of createInterface({ input: child.stdout })) {
    let frame;
    try { frame = JSON.parse(line); } catch { throw new Error("invalid private request frame"); }
    const [method, path, headers, body] = frame;
    const [verb, pin, status, target = endpoint] = sequence[index++];
    const changing = verb === "POST";
    assert.ok(method === verb && path === (changing ? session + "/password" : target),
      "unexpected generated session request");
    const expected = changing ? JSON.stringify({ current_password: password, new_password: replacement }) : null;
    assert.ok(body === expected, "unexpected generated session body");
    // Never log a session binding, even on failure. Forward only the three
    // exact generated headers and the transport's own credentials.
    assert.ok(JSON.stringify(headers) === JSON.stringify([
      ["X-Semaprax-Source", sourceDigest], ["X-Semaprax-Projection", projectionDigest],
      ["X-Semaprax-Session", pin],
    ]), "unexpected generated session headers");
    const auth = method !== "GET" && status !== 403 ? await csrf(active.cookie) : { cookie: active.cookie };
    if (changing) auth["content-type"] = "application/json";
    const response = await fetchLocal(path, { method, body, headers: { ...Object.fromEntries(headers), ...auth } });
    assert.equal(response.status, status);
    const text = await response.text();
    assert.ok(!text.includes(password) && !text.includes(replacement), "credential leaked");
    if (path === session + "/others") assert.equal(await discover(first.cookie, 401), null);
    child.stdin.write(JSON.stringify([response.status, text]) + "\n");
    if (index === sequence.length && active === current) {
      for (const { cookie } of [first, current]) assert.equal(await discover(cookie, 401), null);
      active = await login();
      sequence.push(["POST", active.pin, 204], ["GET", active.pin, 401]);
      child.stdin.write(JSON.stringify([active.pin, password, replacement]) + "\n");
    }
  }
  assert.deepEqual(await exit, [0, null]);
  assert.equal(index, sequence.length);
  assert.equal(await discover(active.cookie, 401), null);
  // Reset the shared attempt budget and verify the new credential persisted.
  fixture = await fixture.restart();
  await post(session, { login: email, password }, 401);
  const ticketSession = await login(replacement);
  child = spawn(binary, ["ticket"], { stdio: ["pipe", "pipe", "inherit"], env: {}, timeout: 30000 });
  const ticketExit = once(child, "close");
  child.stdin.write(JSON.stringify([ticketSession.pin]) + "\n");
  let creates = 0, statusReads = 0, ticketCookie, createTicket, csrfToken, prepared = false;
  for await (const line of createInterface({ input: child.stdout })) {
    let frame;
    try { frame = JSON.parse(line); } catch { throw new Error("invalid private request frame"); }
    const [method, path, headers, body] = frame;
    if (!prepared) {
      assert.ok(method === "GET" && path === session + "/csrf" && body === null &&
        JSON.stringify(headers) === JSON.stringify([
          ["X-Semaprax-Source", sourceDigest], ["X-Semaprax-Projection", projectionDigest],
          ["X-Semaprax-Create-For", "task"], ["X-Semaprax-Session", ticketSession.pin],
        ]), "unexpected generated ticket preparation");
      const response = await fetchLocal(path, { method, headers: { ...Object.fromEntries(headers), cookie: ticketSession.cookie } });
      assert.equal(response.status, 200);
      const seed = response.headers.get("set-cookie").split(";")[0];
      ticketCookie = [ticketSession.cookie, seed].join("; ");
      createTicket = response.headers.get("x-semaprax-create-ticket");
      assert.ok(/^[a-f0-9]{112}$/.test(createTicket), "invalid create ticket");
      const text = await response.text();
      csrfToken = JSON.parse(text).token;
      child.stdin.write(JSON.stringify([response.status, text, [createTicket]]) + "\n");
      prepared = true;
      continue;
    }
    if (method === "GET") {
      assert.equal(path, "/api/task/once");
      assert.equal(body, null);
      const stale = ticketSession.pin === "f".repeat(64) ? "e".repeat(64) : "f".repeat(64);
      const suppliedPin = statusReads === 1 ? stale : ticketSession.pin;
      const suppliedTicket = statusReads === 2 ? "0".repeat(112) : createTicket;
      assert.ok(JSON.stringify(headers) === JSON.stringify([
        ["X-Semaprax-Source", sourceDigest], ["X-Semaprax-Projection", projectionDigest],
        ["X-Semaprax-Create-Ticket", suppliedTicket], ["X-Semaprax-Session", suppliedPin],
      ]), "unexpected generated status headers");
      const response = await fetchLocal(path, { method, headers: { ...Object.fromEntries(headers), cookie: ticketCookie } });
      assert.equal(response.status, [200, 401, 409, 200][statusReads]);
      assert.equal(response.headers.get("set-cookie"), null);
      if (response.status === 200) assert.deepEqual(await response.clone().json(), { committed: statusReads === 3 });
      statusReads++;
      child.stdin.write(JSON.stringify([response.status, await response.text()]) + "\n");
      continue;
    }
    assert.ok(method === "POST" && path === "/api/task/once", "unexpected ticket request");
    assert.ok(JSON.stringify(headers) === JSON.stringify([
      ["X-Semaprax-Source", sourceDigest], ["X-Semaprax-Projection", projectionDigest],
      ["X-Semaprax-Create-Ticket", createTicket], ["X-Semaprax-Session", ticketSession.pin],
      ["X-CSRF-Token", csrfToken],
    ]), "unexpected generated ticket headers");
    assert.ok(body === JSON.stringify({ title: "Ticketed", points: 3, stage: "Open", review: "Open" }),
      "unexpected ticket body");
    const response = await fetchLocal(path, { method, body, headers: {
      ...Object.fromEntries(headers), cookie: ticketCookie, "content-type": "application/json",
    } });
    assert.equal(response.status, creates++ === 0 ? 201 : 409);
    child.stdin.write(JSON.stringify([response.status, await response.text()]) + "\n");
  }
  assert.deepEqual(await ticketExit, [0, null]);
  assert.equal(creates, 2);
  assert.equal(statusReads, 4);
  // Discover both binding fields from the actual signed-in response. The
  // second login supplies a distinct stale binding and must survive logout.
  child = spawn(binary, ["login"], { stdio: ["pipe", "pipe", "inherit"], env: {}, timeout: 30000 });
  const loginExit = once(child, "close");
  child.stdin.write(JSON.stringify([email, replacement]) + "\n");
  let loginCookie, survivor, loginRequests = 0;
  for await (const line of createInterface({ input: child.stdout })) {
    let frame;
    try { frame = JSON.parse(line); } catch { throw new Error("invalid private login frame"); }
    const [method, path, headers, body] = frame;
    if (loginRequests++ === 0) {
      assert.ok(method === "GET" && path === session + "/csrf" && body === null &&
        JSON.stringify(headers) === JSON.stringify([
          ["X-Semaprax-Source", sourceDigest], ["X-Semaprax-Projection", projectionDigest],
        ]), "unexpected generated CSRF request");
      const response = await fetchLocal(path, { method, headers: Object.fromEntries(headers) });
      assert.equal(response.status, 200);
      loginCookie = response.headers.get("set-cookie").split(";")[0];
      const text = await response.text();
      csrfToken = JSON.parse(text).token;
      child.stdin.write(JSON.stringify([response.status, text]) + "\n");
    } else if (loginRequests === 2) {
      assert.ok(method === "POST" && path === session && body === JSON.stringify({ login: email, password: replacement }) &&
        JSON.stringify(headers) === JSON.stringify([
          ["X-Semaprax-Source", sourceDigest], ["X-Semaprax-Projection", projectionDigest], ["X-CSRF-Token", csrfToken],
        ]), "unexpected generated sign-in");
      const response = await fetchLocal(path, { method, body, headers: {
        ...Object.fromEntries(headers), cookie: loginCookie, "content-type": "application/json",
      } });
      assert.equal(response.status, 200);
      loginCookie = response.headers.get("set-cookie").split(";")[0];
      const text = await response.text();
      assert.ok(!text.includes(replacement), "credential leaked");
      survivor = { cookie: loginCookie, pin: await discover(loginCookie, 200) };
      child.stdin.write(JSON.stringify([response.status, text]) + "\n");
      child.stdin.write(JSON.stringify([survivor.pin]) + "\n");
    } else {
      assert.ok(loginRequests === 3 && method === "GET" && path === session && body === null &&
        JSON.stringify(headers) === JSON.stringify([
          ["X-Semaprax-Source", sourceDigest], ["X-Semaprax-Projection", projectionDigest],
        ]), "unexpected generated discovery");
      const response = await fetchLocal(path, { method, headers: { ...Object.fromEntries(headers), cookie: loginCookie } });
      assert.equal(response.status, 200);
      const pin = response.headers.get("x-semaprax-session");
      const ms = response.headers.get("x-semaprax-session-remaining-ms");
      assert.ok(pin === survivor.pin && /^[1-9][0-9]*$/.test(ms), "invalid discovery binding");
      child.stdin.write(JSON.stringify([response.status, await response.text(), [
        ["X-Semaprax-Session", pin], ["X-Semaprax-Session-Remaining-Ms", ms],
      ]]) + "\n");
    }
  }
  assert.deepEqual(await loginExit, [0, null]);
  assert.equal(loginRequests, 3);
  const discovered = await fetchLocal(session, { headers: {
    cookie: ticketSession.cookie, "X-Semaprax-Projection": projectionDigest,
  } });
  assert.equal(discovered.status, 200);
  const livePin = discovered.headers.get("x-semaprax-session");
  const remaining = discovered.headers.get("x-semaprax-session-remaining-ms");
  assert.ok(/^[a-f0-9]{64}$/.test(livePin) && livePin === ticketSession.pin);
  assert.ok(/^[1-9][0-9]*$/.test(remaining));
  await discovered.text();
  child = spawn(binary, ["current"], { stdio: ["pipe", "pipe", "inherit"], env: {}, timeout: 30000 });
  const currentExit = once(child, "close");
  child.stdin.write(JSON.stringify([livePin, remaining, survivor.pin]) + "\n");
  let requests = 0;
  for await (const line of createInterface({ input: child.stdout })) {
    let frame;
    try { frame = JSON.parse(line); } catch { throw new Error("invalid private sign-out frame"); }
    const [method, path, headers, body] = frame;
    const pin = requests === 0 ? survivor.pin : livePin;
    const status = [401, 403, 204][requests++];
    assert.ok(method === "DELETE" && path === session && body === null, "unexpected current-session request");
    assert.ok(JSON.stringify(headers) === JSON.stringify([
      ["X-Semaprax-Source", sourceDigest], ["X-Semaprax-Projection", projectionDigest],
      ["X-Semaprax-Session", pin],
    ]), "unexpected current-session headers");
    const auth = status === 403 ? { cookie: ticketSession.cookie } : await csrf(ticketSession.cookie);
    const response = await fetchLocal(path, { method, headers: { ...Object.fromEntries(headers), ...auth } });
    assert.equal(response.status, status);
    assert.equal(response.headers.get("set-cookie"), null);
    child.stdin.write(JSON.stringify([response.status, await response.text()]) + "\n");
  }
  assert.deepEqual(await currentExit, [0, null]);
  assert.equal(requests, 3);
  assert.equal(await discover(ticketSession.cookie, 401), null);
  assert.ok(await discover(survivor.cookie, 200) === survivor.pin, "second session did not survive logout");
  console.log("authenticated Workboard Rust session clients passed");
} finally {
  if (child && child.exitCode === null) child.kill();
  await stop(fixture);
}
