// Live update witnesses: bounds against a controlled socket, then two
// sessions and two tenants against the generated server.
import assert from "node:assert/strict";
import { EventEmitter } from "node:events";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawn } from "node:child_process";
import { setTimeout as sleep } from "node:timers/promises";
import { pathToFileURL } from "node:url";

const app = path.resolve(process.argv[2]);
const load = (name) => import(pathToFileURL(path.join(app, name)));
const { createLive } = await load("live.mjs");
const { liveBlock } = await load("runtime.js");

assert.deepEqual(liveBlock(": keep-alive\nid: a"), { id: "a", event: null, data: "" });
assert.equal(liveBlock('event: change\ndata: "\u2028"').data, '"\u2028"');

// ---- bounds ----
class Socket extends EventEmitter {
  constructor(slow) { super(); this.slow = slow; this.sent = []; this.destroyed = false; }
  writeHead() {}
  write(text) { this.sent.push(text); return !this.slow; }
  end(text) { this.sent.push(text); this.emit("close"); }
  destroy() { this.destroyed = true; this.emit("close"); }
  changes() { return this.sent.map((s) => liveBlock(s.trimEnd())).filter((b) => b.event === "change").map((b) => JSON.parse(b.data)); }
}
{
  const rows = new Map(), t = { ent: { live: 4, fields: [{ name: "n", type: "int" }] }, rows };
  const session = { c: { u: { id: 1n } }, scope: "s" };
  const create = (bounds) => createLive({
    tables: new Map([["item", t]]), access: () => session, canRead: () => true,
    encode: (_, row) => `{"id":${row.id},"n":${row.n}}`, bounds,
  });
  const open = (live, slow, cursor) => {
    const socket = new Socket(slow);
    return [live.open({ headers: cursor ? { "last-event-id": cursor } : {} }, socket, session), socket];
  };
  const set = (live, id, n) => {
    const old = rows.get(id) ?? null;
    rows.set(id, { id, n });
    live.publish("item", id, old);
  };

  // A stalled reader holds one frame, then loses its connection.
  let live = create({ stallMs: 40, perAccount: 1 });
  const [, stalled] = open(live, true);
  assert.equal(open(live, false)[0], "busy");
  for (let n = 1n; n <= 50n; n++) set(live, 1n, n);
  await sleep(10);
  assert.equal(stalled.sent.length, 1);
  await sleep(80);
  assert.ok(stalled.destroyed);
  assert.equal(open(live, false)[0], null, "its slot is free again");
  live.close();

  // A reader that drains in time gets each row once, at its latest value.
  live = create({});
  const [, slow] = open(live, true);
  set(live, 1n, 60n); set(live, 2n, 1n); set(live, 1n, 61n);
  await sleep(5);
  assert.equal(slow.sent.length, 1);
  slow.slow = false;
  slow.emit("drain");
  assert.deepEqual(slow.changes().map((e) => [e.id, e.row.n]), [[2, 1], [1, 61]]);
  live.close();

  // An oversized row is never queued.
  live = create({ frameBytes: 64 });
  const [, small] = open(live, false);
  set(live, 1n, 62n);
  await sleep(5);
  assert.equal(liveBlock(small.sent.at(-1).trimEnd()).event, "reset");
  live.close();
}

// ---- the generated server ----
const root = fs.mkdtempSync(path.join(os.tmpdir(), "semaprax-live-"));
const data = path.join(root, "data");
let server;
const start = (...flags) => new Promise((resolve, reject) => {
  const child = spawn(process.execPath, [path.join(app, "server.mjs"), "--port", "0", "--data", data, ...flags], { stdio: ["ignore", "pipe", "pipe", "ipc"] });
  let output = "";
  const timer = setTimeout(() => { child.kill(); reject(new Error("startup timeout: " + output)); }, 10000);
  const read = (text) => {
    output += text;
    const match = /listening on (http:\/\/127\.0\.0\.1:\d+)/.exec(output);
    if (match) { clearTimeout(timer); server = { child, url: match[1] }; resolve(); }
  };
  child.stdout.on("data", read);
  child.stderr.on("data", read);
  child.once("close", (code) => { clearTimeout(timer); reject(new Error(`exit ${code}: ${output}`)); });
});
const stop = () => new Promise((resolve) => {
  if (!server || server.child.exitCode !== null) return resolve(server?.child.exitCode);
  server.child.once("exit", resolve);
  server.child.send("semaprax.webapp.stop.v1");
});
const json = async (method, route, sid, value) => {
  const csrf = await fetch(server.url + "/api/session/csrf", { headers: sid ? { cookie: sid } : {} });
  const seed = csrf.headers.get("set-cookie").split(";")[0];
  const response = await fetch(server.url + route, {
    method, body: value === undefined ? undefined : typeof value === "string" ? value : JSON.stringify(value),
    headers: { cookie: [sid, seed].filter(Boolean).join("; "), "x-csrf-token": (await csrf.json()).token, "content-type": "application/json" },
  });
  const text = await response.text();
  return { status: response.status, text, headers: response.headers };
};
const expect = async (status, ...request) => {
  const response = await json(...request);
  assert.equal(response.status, status, response.text);
  return response;
};
const signIn = async (login, password) => {
  const sid = (await expect(200, "POST", "/api/session", "", { login, password })).headers.get("set-cookie").split(";")[0];
  const response = await fetch(server.url + "/api/session", { headers: { cookie: sid } });
  await response.text();
  return { sid, pin: response.headers.get("x-semaprax-session") };
};
const position = async (user) => {
  const response = await fetch(server.url + "/api/task/window?page=1", { headers: { cookie: user.sid, "x-semaprax-session": user.pin } });
  await response.text();
  return response.headers.get("x-semaprax-live");
};
async function subscribe(user, cursor) {
  const abort = new AbortController();
  const response = await fetch(server.url + "/api/~live", { signal: abort.signal, headers: {
    cookie: user.sid, ...(user.pin && { "x-semaprax-session": user.pin }), ...(cursor && { "last-event-id": cursor }),
  } });
  if (response.status !== 200) { await response.text(); return { status: response.status }; }
  assert.match(response.headers.get("content-type"), /^text\/event-stream/);
  const reader = response.body.getReader(), decoder = new TextDecoder();
  let text = "";
  const stream = {
    status: 200, cursor,
    // The next event, or null at the end of the stream.
    async next() {
      for (;;) {
        const end = text.indexOf("\n\n");
        if (end >= 0) {
          const block = liveBlock(text.slice(0, end));
          text = text.slice(end + 2);
          if (block.id) stream.cursor = block.id;
          if (block.event) return block;
          continue;
        }
        const { done, value } = await Promise.race([reader.read(),
          sleep(5000, null, { ref: false }).then(() => { throw new Error("no live event"); })]);
        if (done) return null;
        text += decoder.decode(value, { stream: true });
      }
    },
    async change(id) {
      const block = await stream.next();
      assert.equal(block?.event, "change");
      assert.match(block.data, new RegExp(`^\\{"entity":"task","id":${id},`));
      return block.data;
    },
    async reset() {
      assert.equal((await stream.next())?.event, "reset");
      assert.equal(await stream.next(), null);
    },
    close: () => abort.abort(),
  };
  return stream;
}
const follow = async (user, cursor) => {
  const stream = await subscribe(user, cursor);
  assert.equal((await stream.next()).event, "ready");
  return stream;
};
const task = (team, title, points = "1") => `{"team":${team},"title":"${title}","points":${points}}`;

try {
  await start("--setup", "--live-updates");
  assert.equal((await subscribe({ sid: "" })).status, 401);
  const member = (email, team, admin, password) => ({ email, active: true, admin, team, password });
  await expect(201, "POST", "/api/member", "", member("a@example", 1, true, null));
  await expect(201, "POST", "/api/member", "", member("b@example", 2, false, null));
  await expect(200, "PUT", "/api/member/1", "", member("a@example", 1, true, "password-a"));
  const first = await signIn("a@example", "password-a"), second = await signIn("a@example", "password-a");
  await expect(200, "PUT", "/api/member/2", first.sid, member("b@example", 2, false, "password-b"));
  const other = await signIn("b@example", "password-b");

  // The stream needs the displayed session, not just a cookie.
  assert.equal((await subscribe({ sid: "" })).status, 401);
  assert.equal((await subscribe({ sid: second.sid })).status, 401);
  assert.equal((await subscribe({ sid: second.sid, pin: first.pin })).status, 401);

  // A commit between the read and the subscription is not missed.
  const read = await position(second);
  await expect(201, "POST", "/api/task", first.sid, task(1, "one", "9007199254740993"));
  let screen = await follow(second, read);
  assert.ok((await screen.change(1)).includes('"points":9007199254740993'));
  await expect(200, "PUT", "/api/task/1", first.sid, task(1, "two", "-9223372036854775808"));
  assert.ok((await screen.change(1)).includes('"points":-9223372036854775808'));

  // Each tenant sees its own rows. A hidden change sends nothing, so the
  // next event on either stream is the next visible one.
  const tenant = await follow(other, await position(other));
  await expect(201, "POST", "/api/task", first.sid, task(1, "private"));
  await screen.change(2);
  await expect(201, "POST", "/api/task", first.sid, task(2, "theirs"));
  assert.ok((await tenant.change(3)).includes("theirs"));
  // A row that leaves the readable set is withdrawn without its new values.
  await expect(200, "PUT", "/api/task/2", first.sid, task(2, "moved"));
  assert.equal(await screen.change(2), '{"entity":"task","id":2,"row":null}');
  assert.ok((await tenant.change(2)).includes("moved"));

  // Reconnect. Two missed writes to one row arrive once, as its latest state.
  screen.close();
  await expect(200, "PUT", "/api/task/1", first.sid, task(1, "three"));
  await expect(200, "PUT", "/api/task/1", first.sid, task(1, "four"));
  const missed = screen.cursor;
  screen = await follow(second, missed);
  assert.ok((await screen.change(1)).includes("four"));
  await expect(204, "DELETE", "/api/task/1", first.sid);
  assert.equal(await screen.change(1), '{"entity":"task","id":1,"row":null}');

  // Damaged, foreign and evicted positions all require a fresh read.
  await (await subscribe(second, "x".repeat(48))).reset();
  await (await subscribe(first, screen.cursor)).reset();
  await (await subscribe(other, screen.cursor)).reset();
  for (let n = 0; n < 5; n++) await expect(201, "POST", "/api/task", first.sid, task(1, "fill" + n));
  await (await subscribe(second, missed)).reset();
  for (let id = 4; id <= 8; id++) await screen.change(id);

  // A role change ends the stream and its cursor before any other row.
  const before = tenant.cursor;
  await expect(200, "PUT", "/api/member/2", first.sid, { ...member("b@example", 1, false), password: undefined });
  await expect(201, "POST", "/api/task", first.sid, task(2, "after the role change"));
  await tenant.reset();
  await (await subscribe(other, before)).reset();

  // So does signing out. The other session of this account continues.
  const kept = await follow(first, await position(first));
  await expect(204, "DELETE", "/api/session", second.sid);
  await expect(201, "POST", "/api/task", first.sid, task(1, "after sign-out"));
  await screen.reset();
  assert.equal((await subscribe(second, screen.cursor)).status, 401);
  await kept.change(10);

  // Shutdown ends open streams instead of waiting for them.
  const began = Date.now();
  assert.equal(await stop(), 0);
  assert.ok(Date.now() - began < 5000);
  await kept.reset();

  // Operator opt-in. Without it the declaration exposes nothing.
  await start();
  const again = await signIn("a@example", "password-a");
  assert.equal(await position(again), null);
  assert.equal((await subscribe(again)).status, 403);
  await stop();
  // A restarted process cannot know what an old position missed.
  await start("--live-updates");
  await (await subscribe(await signIn("a@example", "password-a"), kept.cursor)).reset();
} finally {
  await stop();
  fs.rmSync(root, { recursive: true, force: true });
}
