// Scripted check of the checked event scheduler and its trusted Node host.
//   node check.mjs <generated npm dir>
// Every source is an in-memory stream. It starts no child and opens no socket.
import assert from "node:assert/strict";
import { getEventListeners } from "node:events";
import fs from "node:fs";
import path from "node:path";
import { performance } from "node:perf_hooks";
import { PassThrough, Readable } from "node:stream";
import { setImmediate as tick, setTimeout as sleep } from "node:timers/promises";
import { pathToFileURL } from "node:url";

import { grant, replay, revoke, select } from "./select.mjs";

const [packageDir] = process.argv.slice(2);
if (!packageDir) {
  console.error("usage: node check.mjs <generated npm dir>");
  process.exit(2);
}
const generated = (name) => path.join(path.resolve(packageDir), name);
const bindings = await import(pathToFileURL(generated("semaprax.bindings.js")));
const wasm = new Uint8Array(fs.readFileSync(generated("app.wasm")));
const api = await bindings.default(wasm);
const freshApi = await bindings.default(wasm);

const TAGS = ["terminal", "child", "socket"];
const WATCHED = ["readable", "data", "end", "close", "error"];
const HOT_BUFFER = 4;
const Q = "q".charCodeAt(0);

const listeners = (stream) => WATCHED.map((name) => stream.listenerCount(name));
const tagsOf = (events) => events.map((event) => event.tag);

async function within(promise) {
  const late = new AbortController();
  try {
    return await Promise.race([
      promise,
      sleep(10_000, null, { signal: late.signal }).then(() => assert.fail("select never settled")),
    ]);
  } finally {
    late.abort();
  }
}

/** One granted source. `lateWrite` writes during release, before destruction. */
function source(tag, { stream = new PassThrough(), keepOpen = false, lateWrite = false, closeFails = false } = {}) {
  const item = { tag, stream, reads: 0, closes: 0, closed: false, before: listeners(stream) };
  const read = stream.read;
  stream.read = function countedRead(...args) {
    // Node calls read(0) itself to refill a buffer. It consumes nothing.
    if (args[0] !== 0) item.reads += 1;
    return read.apply(this, args);
  };
  item.handle = grant(tag, stream, async () => {
    item.closes += 1;
    if (lateWrite) {
      assert.equal(stream.destroyed, false);
      stream.write("late");
    }
    await tick();
    if (!keepOpen) stream.destroy();
    item.closed = true;
    if (closeFails) throw new Error("scripted close failure");
  });
  return item;
}

const sources = (overrides = {}) => TAGS.map((tag) => source(tag, overrides[tag]));
const handles = (set) => set.map((item) => item.handle);

/** Never blocks: each read synchronously produces another byte. */
function hotStream() {
  const stream = new Readable({
    highWaterMark: HOT_BUFFER,
    read() {
      stream.produced += 1;
      this.push(Buffer.from("h"));
    },
  });
  stream.produced = 0;
  return stream;
}

function assertReleased(set) {
  for (const item of set) {
    assert.equal(item.closes, 1, `${item.tag}: close count`);
    assert.ok(item.closed, `${item.tag}: select settled before close finished`);
    assert.deepEqual(listeners(item.stream), item.before, `${item.tag}: listeners left attached`);
  }
}

/** Starts select. `done` checks what every accepted run must satisfy. */
function start(set, { controller = new AbortController(), onEvent, ...options } = {}) {
  const seen = [];
  let flowing = false;
  const pending = select(api, handles(set), {
    signal: controller.signal,
    timeoutMs: 5_000,
    maxEvents: 64,
    ...options,
    // An assertion here would be reported as a handler failure, so only record.
    onEvent(event) {
      seen.push({ tag: event.tag, byte: event.byte });
      flowing ||= set.some(({ stream }) =>
        stream.readableFlowing === true || stream.listenerCount("data") > 0);
      return onEvent?.(event, seen.length);
    },
  });
  const done = (async () => {
    const result = await within(pending);
    assert.deepEqual(Object.keys(result).sort(), ["events", "reason", "score"]);
    assert.deepEqual(result.events, seen, "reported events differ from delivered events");
    assert.ok(!flowing, "a source was switched to flowing mode");
    assert.ok(Number.isSafeInteger(result.score));
    assert.equal(replay(api, result.events), result.score, "replay differs from the live score");
    assertReleased(set);
    assert.equal(getEventListeners(controller.signal, "abort").length, 0, "abort listener left");
    return result;
  })();
  return { controller, seen, done };
}

const cases = {
  async equal_peers_rotate_and_reach_eof() {
    const set = sources();
    // A child "q" is data. 0 and 255 must stay distinct from EOF.
    const data = [[97, 98, 99], [Q, 101, 102], [0, 255, 105]];
    set.forEach(({ stream }, index) => stream.end(Buffer.from(data[index])));
    await tick();
    const { reason, events } = await start(set).done;
    assert.equal(reason, "eof");
    assert.deepEqual(
      events.filter((event) => event.byte !== null),
      [0, 1, 2].flatMap((round) => TAGS.map((tag, index) => ({ tag, byte: data[index][round] }))),
    );
    TAGS.forEach((tag, index) => assert.deepEqual(
      events.filter((event) => event.tag === tag).map((event) => event.byte),
      [...data[index], null],
      `${tag}: byte order and one final EOF`,
    ));
  },

  async replay_depends_on_order_only() {
    const set = sources();
    set.forEach(({ stream }, index) => stream.end(Buffer.from([97 + index])));
    await tick();
    const { events, score } = await start(set).done;
    const captured = JSON.parse(JSON.stringify(events));
    assert.equal(replay(api, captured), score);
    assert.equal(replay(freshApi, captured), score, "score depends on instance state");
    const [first, second, ...rest] = captured;
    assert.notEqual(replay(api, [second, first, ...rest]), score, "score ignores event order");
  },

  async hot_child_cannot_starve_peers() {
    const hot = hotStream();
    const set = sources({ child: { stream: hot } });
    const [terminal, , socket] = set;
    terminal.stream.write("ab");
    socket.stream.write("xy");
    await tick();
    const { reason, events } = await start(set, {
      onEvent: (_, count) => { if (count === 20) terminal.stream.write("q"); },
    }).done;
    assert.equal(reason, "quit");
    assert.deepEqual(tagsOf(events.slice(0, 6)), [...TAGS, ...TAGS]);
    assert.ok(events.slice(6, 20).every((event) => event.tag === "child"));
    assert.deepEqual(events.at(-1), { tag: "terminal", byte: Q });
    // A ready source waits for at most one event from each of its two peers.
    assert.ok(events.length <= 23, `quit key waited for ${events.length - 21} events`);
    const delivered = events.filter((event) => event.tag === "child").length;
    assert.ok(hot.produced <= delivered + HOT_BUFFER + 2, "the hot producer outran backpressure");
  },

  async hot_child_cannot_starve_the_event_loop() {
    const controller = new AbortController();
    const { reason } = await start(sources({ child: { stream: hotStream() } }), {
      controller,
      maxEvents: 4096,
      // Real keys, signals and deadlines all arrive through the event loop.
      onEvent: (_, count) => { if (count === 3) setImmediate(() => controller.abort()); },
    }).done;
    assert.equal(reason, "cancelled");
  },

  async idle_blocks_then_shows_progress_before_eof() {
    const set = sources();
    const run = start(set);
    await sleep(20);
    const reads = set.map((item) => item.reads);
    const mark = performance.eventLoopUtilization();
    await sleep(100);
    const { utilization } = performance.eventLoopUtilization(mark);
    assert.deepEqual(set.map((item) => item.reads), reads, "idle sources were polled");
    assert.ok(utilization < 0.5, `event loop was ${utilization} busy while idle`);
    assert.equal(run.seen.length, 0);
    set[1].stream.write("p");
    await sleep(50);
    assert.deepEqual(run.seen, [{ tag: "child", byte: 112 }], "no live progress before EOF");
    run.controller.abort();
    assert.equal((await run.done).reason, "cancelled");
  },

  async deadline_while_idle() {
    const started = performance.now();
    const { reason, events } = await start(sources(), { timeoutMs: 50 }).done;
    const elapsed = performance.now() - started;
    assert.equal(reason, "timeout");
    assert.deepEqual(events, []);
    assert.ok(elapsed >= 45 && elapsed < 3_000, `deadline fired after ${elapsed} ms`);
  },

  async cancelled_before_start() {
    const set = sources();
    set[0].stream.write("a");
    const controller = new AbortController();
    controller.abort();
    const { reason, events } = await start(set, { controller }).done;
    assert.equal(reason, "cancelled");
    assert.deepEqual(events, []);
  },

  async budget_stops_with_bounded_lookahead() {
    const set = sources({ child: { keepOpen: true } });
    const child = set[1].stream;
    child.write(Buffer.alloc(64, 99));
    await tick();
    const { reason, events } = await start(set, { maxEvents: 6 }).done;
    assert.equal(reason, "budget");
    assert.equal(events.length, 6);
    assert.ok(child.readableLength >= 64 - 6 - 1, "more than one byte was read ahead");
    child.destroy();
  },

  async revoked_active_set_releases_all() {
    for (const busy of [false, true]) {
      const set = sources(busy ? { child: { stream: hotStream() } } : {});
      const run = start(set, {
        onEvent: (_, count) => { if (count === 2) revoke(set[0].handle); },
      });
      if (!busy) {
        await tick();
        assert.equal(revoke(set[0].handle), true);
      }
      const result = await run.done;
      assert.equal(result.reason, "denied");
      await tick();
      assert.equal(run.seen.length, busy ? 2 : 0);
    }
  },

  async async_handler_rejection_still_drains() {
    const set = sources();
    set[1].stream.write("a");
    const run = start(set, { onEvent: async () => { throw new Error("async"); } });
    assert.equal((await run.done).reason, "handler");
  },

  async quit_is_final() {
    const keepOpen = { keepOpen: true, lateWrite: true };
    const set = sources({ terminal: keepOpen, child: keepOpen, socket: keepOpen });
    set[0].stream.write("qz");
    await tick();
    const run = start(set);
    const { reason, events } = await run.done;
    assert.equal(reason, "quit");
    assert.deepEqual(events, [{ tag: "terminal", byte: Q }]);
    const reads = set.map((item) => item.reads);
    await sleep(20);
    assert.equal(run.seen.length, 1, "an event was delivered after quit");
    assert.equal(events.length, 1, "the report changed after quit");
    assert.deepEqual(set.map((item) => item.reads), reads, "a source was read after quit");
    for (const { stream } of set) stream.destroy();
  },

  async handler_failure_keeps_current_event() {
    const set = sources();
    for (const { stream } of set) stream.write("ab");
    await tick();
    const { reason, events } = await start(set, {
      onEvent: (_, count) => { if (count === 2) throw new Error("scripted handler failure"); },
    }).done;
    assert.equal(reason, "handler");
    assert.deepEqual(tagsOf(events), ["terminal", "child"]);
  },

  async source_error_releases_every_source() {
    const set = sources();
    const run = start(set);
    await tick();
    set[2].stream.destroy(new Error("scripted source failure"));
    assert.equal((await run.done).reason, "error");
  },

  async failed_close_does_not_skip_peers() {
    const set = sources({ terminal: { closeFails: true } });
    set[0].stream.write("q");
    await tick();
    const result = await within(select(api, handles(set), {
      signal: new AbortController().signal, timeoutMs: 5_000, maxEvents: 4, onEvent() {},
    }));
    assert.equal(result.reason, "error");
    assertReleased(set);
  },

  async refused_sets_are_untouched() {
    const set = sources();
    const [terminal, child, socket] = set;
    const otherTerminal = source("terminal");
    const revoked = source("socket");
    revoke(revoked.handle);
    const spent = sources();
    spent[0].stream.write("q");
    await start(spent).done;

    for (const { stream } of set) stream.write("a");
    await tick();
    const live = [...set, otherTerminal];
    const reads = live.map((item) => item.reads);
    const refused = {
      revoked: [terminal, child, revoked],
      stale: [terminal, child, spent[2]],
      duplicate_handle: [terminal, terminal, socket],
      duplicate_tag: [terminal, otherTerminal, socket],
      missing: [terminal, child],
      forged: [terminal, child, { handle: {} }],
    };
    for (const [name, attempt] of Object.entries(refused)) {
      let calls = 0;
      const { reason, events } = await within(select(api, handles(attempt), {
        signal: new AbortController().signal,
        timeoutMs: 5_000,
        maxEvents: 4,
        onEvent: () => { calls += 1; },
      }));
      assert.equal(reason, "denied", name);
      assert.deepEqual([events.length, calls], [0, 0], name);
      assert.deepEqual(live.map((item) => item.reads), reads, `${name}: a source was read`);
      assert.ok(live.every((item) => item.closes === 0), `${name}: a source was closed`);
      assert.ok(spent.every((item) => item.closes === 1), `${name}: a spent source was closed again`);
    }
    // A refusal spends nothing, so the same grants still work.
    const { reason, events } = await start(set, { maxEvents: 3 }).done;
    assert.equal(reason, "budget");
    assert.deepEqual(tagsOf(events), TAGS);
    otherTerminal.stream.destroy();
    revoked.stream.destroy();
  },

  async event_limit_is_bounded() {
    for (const maxEvents of [0, 1.5, 4097]) {
      const set = sources();
      set[0].stream.write("q");
      await tick();
      let calls = 0;
      await assert.rejects(within(select(api, handles(set), {
        signal: new AbortController().signal,
        timeoutMs: 200,
        maxEvents,
        onEvent: () => { calls += 1; },
      })), TypeError);
      assert.equal(calls, 0, `maxEvents ${maxEvents} was accepted`);
      for (const { stream } of set) stream.destroy();
    }
  },
};

const report = {
  schema: "semaprax.event-dashboard-check.v1",
  status: "failed",
  evidence: "scripted in-memory Node streams",
  nonclaims: ["no real terminal, child process or socket was tested"],
  passed: [],
};
let current = null;
try {
  for (const [name, run] of Object.entries(cases)) {
    current = name;
    await run();
    report.passed.push(name);
  }
  report.status = "passed";
} catch (error) {
  report.failure = { case: current, message: String(error?.stack ?? error) };
  process.exitCode = 1;
}
process.stdout.write(`${JSON.stringify(report, null, 2)}\n`);
