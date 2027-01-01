// node drain.mjs /path/to/generated/tickets (Node.js 22+, includes a 10 s timeout)
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { connect } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";

const script = resolve(process.argv[2], "server.mjs");
const dir = mkdtempSync(join(tmpdir(), "tickets-drain-"));
const args = [script, "--data", dir, "--host", "127.0.0.1", "--port", "0"];
const lock = join(dir, ".writer-lock");
const owner = () => readFileSync(join(lock, "owner.json"), "utf8");
const state = () => readFileSync(join(dir, "state.json"), "utf8");
const stop = "semaprax.webapp.stop.v1";
const tickets = [];

async function serve(check) {
  const child = spawn(process.execPath, args, { stdio: ["ignore", "pipe", "pipe", "ipc"] });
  const closed = once(child, "close");
  let stdout = "", stderr = "";
  child.stdout.on("data", bytes => { stdout += bytes; });
  child.stderr.on("data", bytes => { stderr += bytes; });
  const deadline = setTimeout(() => child.kill("SIGKILL"), 25000);
  try {
    async function until(ready) {
      while (!ready()) {
        assert.ok(child.exitCode === null && child.signalCode === null, stdout + stderr);
        await delay(10);
      }
    }
    const listening = /listening on (http:\/\/127\.0\.0\.1:\d+)\//;
    await until(() => listening.test(stdout));
    const base = listening.exec(stdout)[1];
    const claim = owner();
    assert.equal(JSON.parse(claim).pid, child.pid);
    async function drain(method) {
      if (method === "ipc") child.send(stop);
      else assert.ok(child.kill(method));
      await until(() => stderr.includes("server draining"));
    }
    const expected = await check({ base, drain, claim });
    assert.deepEqual(await closed, [expected, null], stderr);
    assert.equal(existsSync(lock), false, "writer claim survived process exit");
    if (expected === 1) assert.match(stderr, /server shutdown timed out/);
  } finally {
    clearTimeout(deadline);
    if (child.exitCode === null && child.signalCode === null) child.kill("SIGKILL");
    await closed;
  }
}

async function get(base, path) {
  const res = await fetch(base + path, { redirect: "error", signal: AbortSignal.timeout(5000) });
  assert.equal(res.status, 200);
  return res;
}

async function partial({ base, drain, claim }, method, stalled = false) {
  const csrf = await get(base, "/api/session/csrf");
  const cookie = csrf.headers.get("set-cookie").split(";")[0];
  const { token } = await csrf.json();
  const ticket = { contact: "owner@example.test", message: method, note_code: "saved", urgent: false };
  const body = JSON.stringify(ticket);
  const { host, hostname, port } = new URL(base);
  const headers = [
    "POST /api/ticket HTTP/1.1", "Host: " + host, "Cookie: " + cookie,
    "X-CSRF-Token: " + token, "Content-Type: application/json", "Content-Length: " + Buffer.byteLength(body),
  ].join("\r\n");
  const socket = connect({ host: hostname, port: Number(port) });
  let reply = "";
  socket.setEncoding("utf8");
  socket.on("data", text => { reply += text; });
  let socketError;
  socket.on("error", error => { socketError = error; });
  const closed = new Promise(resolve => socket.once("close", resolve));
  try {
    await once(socket, "connect");
    // 100 Continue proves the server parsed this request before shutdown.
    socket.write(headers + "\r\nExpect: 100-continue\r\n\r\n" + body.slice(0, -1));
    while (!reply.includes("100 Continue\r\n\r\n")) {
      assert.ok(!socket.destroyed, reply);
      await delay(10);
    }
    const start = performance.now();
    await drain(method);
    assert.equal(owner(), claim);
    if (stalled) {
      await closed;
      if (socketError) assert.equal(socketError.code, "ECONNRESET");
      const elapsed = performance.now() - start;
      assert.ok(elapsed >= 9900 && elapsed < 15000, "shutdown took " + elapsed + " ms");
      assert.doesNotMatch(reply, /201 Created/);
      return 1;
    }

    const other = spawnSync(process.execPath, args, { timeout: 5000, encoding: "utf8" });
    assert.ifError(other.error);
    assert.equal(other.status, 1, other.stderr);
    assert.match(other.stderr, /data directory already has a writer claim/);
    assert.equal(owner(), claim);
    const fresh = connect({ host: hostname, port: Number(port) });
    try { await assert.rejects(once(fresh, "connect"), { code: "ECONNREFUSED" }); }
    finally { fresh.destroy(); }

    // Complete the accepted body and pipeline another valid POST on the
    // same active connection. Only the first may reach the application.
    socket.write(body.slice(-1) + headers + "\r\n\r\n" + body);
    await closed;
    assert.ifError(socketError);
    assert.deepEqual([...reply.matchAll(/HTTP\/1\.1 (\d{3})/g)].map(m => m[1]), ["100", "201", "503"]);
    const refused = reply.indexOf("HTTP/1.1 503");
    assert.match(reply.slice(refused), /\r\nconnection: close\r\n/i);
    const saved = { id: tickets.length + 1, ...ticket };
    assert.ok(reply.slice(0, refused).includes(JSON.stringify(saved)), reply);
    tickets.push(saved);
    return 0;
  } finally { socket.destroy(); }
}

async function restart() {
  await serve(async ({ base, drain }) => {
    assert.deepEqual(await (await get(base, "/api/ticket")).json(), tickets);
    const audit = await (await get(base, "/api/audit")).json();
    assert.equal(audit.length, tickets.length);
    await drain(process.platform === "win32" ? "ipc" : "SIGINT");
    return 0;
  });
}

try {
  // Windows SIGTERM forcibly kills a process. Exercise private IPC everywhere.
  for (const method of process.platform === "win32" ? ["ipc"] : ["SIGTERM", "ipc"]) {
    await serve(server => partial(server, method));
    await restart();
  }
  const before = state();
  await serve(server => partial(server, "ipc", true));
  assert.equal(state(), before);
  await restart();
  console.log("Tickets drain, admission, writer exclusion, restart and timeout checks passed");
} finally { rmSync(dir, { recursive: true, force: true }); }
