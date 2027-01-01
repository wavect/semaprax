// Live event dashboard: a real terminal, a spawned Node child and a loopback TCP socket.
//   node live.mjs <generated npm dir> <case> --terminal
// The `quit` case also works by hand in a terminal: press q to stop it.
// stdin is opened only with --terminal. JSON lines go to stdout: ready, one line
// per event, then a report. live.py drives every case through a PTY.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import path from "node:path";
import { pathToFileURL } from "node:url";

const QUIT = "q".charCodeAt(0);
const CALL_MS = 15_000;
// child: what the fixed child program does. socket: what the peer sends.
const CASES = {
  quit: { child: "ticks", socket: "s", reason: "quit" },
  peer_eof: { child: "text", socket: "z", endSocket: true, reason: "quit" },
  budget: { child: "hot", socket: "s".repeat(20), maxEvents: 64, reason: "budget" },
  cancel: { child: "idle", reason: "cancelled", idle: true },
  deadline: { child: "idle", timeoutMs: 500, reason: "timeout", idle: true },
  handler: { child: "ticks", reason: "handler" },
  denied: { child: "text", timeoutMs: 500, reason: "timeout" },
};

const [packageDir, name, flag, ...extra] = process.argv.slice(2);
if (!packageDir || !Object.hasOwn(CASES, name ?? "") || flag !== "--terminal" || extra.length) {
  console.error(`usage: node live.mjs <generated npm dir> <${Object.keys(CASES).join("|")}> --terminal`);
  process.exit(2);
}
const plan = CASES[name];

// The child exits when its stdin closes, so it cannot outlive this process.
// `text` closes its stdout but keeps running: Node resumes, and so discards,
// unread child output once the child exits.
const CHILD = `
const fs = require("node:fs");
const mode = process.argv[1];
process.stdin.on("end", () => process.exit(0)).resume();
if (mode === "text") { fs.writeSync(1, "abc"); fs.closeSync(1); }
if (mode === "ticks" || mode === "hot") process.stdout.on("error", () => process.exit(0));
if (mode === "ticks") setInterval(() => process.stdout.write("c"), 10);
if (mode === "hot") {
  const block = Buffer.alloc(4096, "c");
  const next = () => process.stdout.write(block, () => setImmediate(next));
  next();
}`;

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const emit = (value) => process.stdout.write(`${JSON.stringify(value)}\n`);
const closed = (stream) => stream.closed
  ? Promise.resolve()
  : new Promise((resolve) => stream.once("close", resolve));
async function buffered(stream, bytes) {
  const end = performance.now() + 5_000;
  while (stream.readableLength < bytes) {
    assert.ok(performance.now() < end, "a source did not buffer its data");
    await sleep(5);
  }
}

// ------------------------------------------------------------- sources

const WATCHED = ["readable", "data", "end", "error", "close"];
const listeners = (stream) => WATCHED.map((event) => stream.listenerCount(event));
// Node itself may add one `end` listener to a socket when it reads EOF.
const added = ({ readable, before }) => WATCHED.filter((event, index) =>
  readable.listenerCount(event) > before[index] + (event === "end" ? 1 : 0));
const sources = [];

/** `release` runs once. `closes` counts how often the selector asked for it. */
function source(tag, readable, release) {
  readable.on("error", () => {});
  readable.pause();
  let released;
  const item = {
    tag,
    readable,
    closes: 0,
    before: listeners(readable),
    release: () => (released ??= release()),
    close: async () => {
      item.closes += 1;
      await item.release();
    },
  };
  sources.push(item);
  return item;
}

function openTerminal() {
  const input = process.stdin;
  assert.ok(input.isTTY, "stdin is not a terminal");
  const item = source("terminal", input, async () => {
    input.setRawMode(false);
    input.destroy();
    await closed(input);
  });
  input.setRawMode(true);
  assert.equal(input.isRaw, true);
  return item;
}

async function openChild(mode) {
  const child = spawn(process.execPath, ["-e", CHILD, mode], {
    env: {}, shell: false, stdio: ["pipe", "pipe", "ignore"],
  });
  child.stdin.on("error", () => {});
  const exit = new Promise((resolve) => {
    child.once("exit", (code, signal) => resolve({ code, signal }));
    child.once("error", (error) => resolve({ error: error.code }));
  });
  const item = source("child", child.stdout, async () => {
    item.runningAtClose = child.exitCode === null && child.signalCode === null;
    child.kill("SIGKILL");
    child.stdin.destroy();
    child.stdout.destroy();
    item.exit = await exit;
  });
  item.pid = child.pid;
  return item;
}

async function openSocket() {
  const server = net.createServer();
  let client;
  let peer;
  const release = async () => {
    const stopped = new Promise((resolve) => server.close(resolve));
    for (const end of [client, peer]) end?.destroy();
    await Promise.all([client, peer].filter(Boolean).map(closed));
    await stopped;
  };
  try {
    await new Promise((resolve, reject) => {
      server.once("error", reject);
      server.listen(0, "127.0.0.1", resolve);
    });
    const accepted = new Promise((resolve) => server.once("connection", resolve));
    client = net.connect({ host: "127.0.0.1", port: server.address().port, highWaterMark: 1024 });
    await new Promise((resolve, reject) => {
      client.once("connect", resolve);
      client.once("error", reject);
    });
    peer = await accepted;
    peer.on("error", () => {});
  } catch (error) {
    await release();
    throw error;
  }
  const item = source("socket", client, release);
  item.peer = peer;
  return item;
}

// ---------------------------------------------------------------- run

const controller = new AbortController();
for (const signal of ["SIGINT", "SIGTERM", "SIGHUP"]) process.on(signal, () => controller.abort());

const report = { case: name };
try {
  const { grant, replay, revoke, select } = await import(new URL("./select.mjs", import.meta.url));
  const directory = path.resolve(packageDir);
  const { instantiate } = await import(pathToFileURL(path.join(directory, "semaprax.bindings.js")));
  const wasm = new Uint8Array(fs.readFileSync(path.join(directory, "app.wasm")));
  const api = await instantiate(wasm);

  const terminal = openTerminal();
  const child = await openChild(plan.child);
  let socket = await openSocket();
  const allow = (item) => grant(item.tag, item.readable, item.close);
  let handles = [terminal, child, socket].map(allow);

  const seen = [];
  let maxBuffered = 0;
  const options = {
    signal: controller.signal,
    timeoutMs: plan.timeoutMs ?? CALL_MS,
    maxEvents: plan.maxEvents ?? 4096,
    onEvent: (event) => {
      seen.push({ tag: event.tag, byte: event.byte });
      maxBuffered = Math.max(maxBuffered, child.readable.readableLength);
      emit({ event: seen.at(-1) });
      if (name === "handler" && event.tag === "child") throw new Error("scripted handler failure");
    },
  };
  const refuse = async (label, set) => {
    const count = seen.length;
    const result = await select(api, set, options);
    assert.equal(result.reason, "denied", label);
    assert.deepEqual(result.events, [], label);
    assert.equal(seen.length, count, `${label}: callback ran`);
  };

  if (name === "denied") {
    await buffered(child.readable, 3);
    await refuse("duplicate handle", [handles[0], handles[1], handles[1]]);
    await refuse("forged handle", [handles[0], handles[1], {}]);
    revoke(handles[2]);
    await refuse("revoked handle", handles);
    assert.deepEqual([terminal.closes, child.closes], [0, 0], "a refused set was closed");
    assert.equal(child.readable.readableLength, 3, "a refused set was read");
    assert.deepEqual(added(child), [], "a refused set was observed");
    // The other two grants were not consumed, so they still work with a new socket.
    socket = await openSocket();
    handles = [handles[0], handles[1], allow(socket)];
  }
  if (plan.socket) socket.peer[plan.endSocket ? "end" : "write"](plan.socket);
  if (name === "budget") {
    await buffered(socket.readable, plan.socket.length);
    await buffered(child.readable, 1);
  }

  emit({ ready: true });
  const cpu = process.cpuUsage();
  const started = performance.now();
  const result = await select(api, handles, options);
  const elapsedMs = performance.now() - started;
  const used = process.cpuUsage(cpu);
  const { reason, events, score } = result;

  assert.equal(reason, plan.reason);
  assert.deepEqual(events, seen, "the callback and the result differ");
  const active = [terminal, child, socket];
  assert.deepEqual(active.map((item) => item.closes), [1, 1, 1], "each source must be closed once");
  for (const item of active) {
    assert.ok(item.readable.destroyed, `${item.tag} is still open`);
    assert.deepEqual(added(item), [], `${item.tag} kept listeners`);
  }
  assert.ok(child.exit && !child.exit.error, "the child was not reaped");
  assert.throws(() => process.kill(child.pid, 0), { code: "ESRCH" });

  const bytes = (tag) => events.filter((event) => event.tag === tag).map((event) => event.byte);
  if (reason === "quit") assert.deepEqual(events.at(-1), { tag: "terminal", byte: QUIT });
  if (name === "quit") {
    assert.ok(child.runningAtClose, "the child stopped before the quit key");
    assert.ok(!bytes("child").includes(null));
  }
  if (name === "peer_eof" || name === "denied") assert.deepEqual(bytes("child"), [97, 98, 99, null]);
  if (name === "peer_eof") assert.deepEqual(bytes("socket"), [122, null]);
  if (name === "handler") assert.equal(events.at(-1).tag, "child");
  if (name === "budget") {
    assert.equal(events.length, plan.maxEvents);
    assert.equal(bytes("socket").length, plan.socket.length);
    // While the socket has data, each other source gets at most one turn.
    const turns = events.flatMap((event, index) => (event.tag === "socket" ? [index] : []));
    assert.ok(turns.every((turn, index) => turn - (turns[index - 1] ?? -1) <= 3), "the socket starved");
    // Node may add one 64 KiB read to a buffer that is just below its limit.
    assert.ok(maxBuffered <= child.readable.readableHighWaterMark + 65_536, "unbounded child buffer");
  }
  if (plan.idle) {
    assert.deepEqual(events, []);
    assert.ok((used.user + used.system) / 1000 < elapsedMs / 2, "the idle wait used the CPU");
  }
  if (reason === "timeout") assert.ok(elapsedMs >= plan.timeoutMs - 20, "the deadline came early");

  await refuse("consumed handles", handles);
  await sleep(50);
  assert.equal(seen.length, events.length, "an event arrived after shutdown");
  assert.ok(Number.isSafeInteger(score));
  const captured = JSON.parse(JSON.stringify(events));
  assert.equal(replay(api, captured), score);
  assert.equal(replay(await instantiate(wasm), captured), score, "replay in a new instance differs");

  Object.assign(report, {
    status: "passed",
    reason,
    score,
    events: events.length,
    byTag: Object.fromEntries(active.map(({ tag }) => [tag, bytes(tag).length])),
    elapsedMs: Math.round(elapsedMs),
    childPid: child.pid,
    childExit: child.exit,
  });
} catch (error) {
  Object.assign(report, { status: "failed", error: String(error?.stack ?? error).slice(0, 2000) });
  process.exitCode = 1;
} finally {
  const settled = await Promise.allSettled(sources.map((item) => item.release()));
  if (settled.some((item) => item.status === "rejected")) {
    report.status = "failed";
    report.cleanup = settled.map((item) => String(item.reason ?? "ok"));
    process.exitCode = 1;
  }
}
// No process.exit here: a leaked timer, socket or child would keep the process
// alive, and live.py fails the case when that happens.
emit({ report });
