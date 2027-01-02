// Focused regression and matched on/off cost report for the checked tracer.
//   node [--expose-gc] check.mjs <generated npm dir>
// Opens no socket. One JSON report goes to stdout; any failed check exits nonzero.
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { PerformanceObserver } from "node:perf_hooks";
import { pathToFileURL } from "node:url";
import { gzipSync } from "node:zlib";
import { createTracer } from "./trace.mjs";

const packageDir = process.argv[2];
if (!packageDir) {
  console.error("usage: node [--expose-gc] check.mjs <generated npm dir>");
  process.exit(2);
}
const file = (name) => path.join(path.resolve(packageDir), name);
const { instantiate } = await import(pathToFileURL(file("semaprax.bindings.js")).href);
const api = await instantiate(new Uint8Array(fs.readFileSync(file("app.wasm"))));

const TRACE = "4bf92f3577b34da6a3ce929d0e0e4736";
const PARENT = "00f067aa0ba902b7";
const INBOUND = `00-${TRACE}-${PARENT}-01`;
const SECRET = "secret-canary-4057";
const RECORD_KEYS = [
  "endTimeUnixNano", "events", "name", "parentSpanId", "spanId", "startTimeUnixNano", "status", "traceId",
];

function seeded(seed) {
  let state = seed;
  return (length) => Uint8Array.from({ length }, () => {
    state = (Math.imul(state, 1103515245) + 12345) >>> 0;
    return state >>> 24;
  });
}
function clock(start = 1_700_000_000_000_000_000n) {
  let time = start;
  return () => (time += 1000n);
}
const tracer = (options = {}) => createTracer(api, {
  granted: true, sampled: true, capacity: 16, random: seeded(1), now: clock(), ...options,
});

const cases = [];
function check(name, run) {
  try {
    run();
  } catch (error) {
    error.message = `${name}: ${error.message}`;
    throw error;
  }
  cases.push(name);
}

/** One browser action and the service request it causes. Spans may be null. */
function request(browser, service) {
  const action = browser.order(1n, null);
  const inbound = service.order(2n, action?.traceparent ?? null);
  service.order(4n, inbound, { count: 1 });
  const work = service.order(3n, inbound);
  service.order(5n, work, { count: 3 });
  work?.end("ok");
  service.order(5n, inbound, { count: 1 });
  inbound?.end("ok");
  browser.order(5n, action, { count: 1 });
  action?.end("ok");
}
const SPANS = 3;
const EVENTS = 4;

function correlated(seed) {
  const browser = tracer({ random: seeded(seed) });
  const service = tracer({ random: seeded(seed + 1), now: clock(1_700_000_000_000_100_000n) });
  request(browser, service);
  return [...browser.drain(), ...service.drain()];
}

check("correlated_request_fields", () => {
  const records = correlated(10);
  assert.equal(records.length, SPANS);
  for (const record of records) {
    assert.deepEqual(Object.keys(record).sort(), RECORD_KEYS);
    assert.match(record.traceId, /^(?!0{32})[0-9a-f]{32}$/);
    assert.match(record.spanId, /^(?!0{16})[0-9a-f]{16}$/);
    assert.match(record.startTimeUnixNano, /^\d+$/);
    assert.match(record.endTimeUnixNano, /^\d+$/);
    assert.equal(record.status, "ok");
    for (const event of record.events) assert.deepEqual(Object.keys(event).sort(), ["count", "name"]);
  }
  const named = (name) => records.find((record) => record.name === name);
  assert.deepEqual(named("service.request").events, [{ name: "accepted", count: 1 }, { name: "done", count: 1 }]);
  assert.deepEqual(named("service.work").events, [{ name: "done", count: 3 }]);
});

check("deterministic_replay", () => {
  assert.equal(JSON.stringify(correlated(10)), JSON.stringify(correlated(10)));
  assert.notEqual(correlated(10)[0].traceId, correlated(20)[0].traceId);
});

check("remote_parent_and_propagated_header", () => {
  const t = tracer();
  const span = t.start("service.request", INBOUND);
  assert.match(span.traceparent, new RegExp(`^00-${TRACE}-[0-9a-f]{16}-01$`));
  assert.equal(span.end("ok"), true);
  const [record] = t.drain();
  assert.deepEqual([record.traceId, record.parentSpanId], [TRACE, PARENT]);
  assert.equal(span.traceparent.split("-")[2], record.spanId);
  assert.ok(t.start("service.request", INBOUND.slice(0, -2) + "03"));
  assert.equal(t.start("service.request", INBOUND.slice(0, -2) + "02"), null);
});

check("malformed_or_unsampled_context", () => {
  const t = tracer();
  const rejected = [
    "", "00", INBOUND.slice(0, -1), `${INBOUND}0`, `${INBOUND}-00`, ` ${INBOUND}`, `${INBOUND}\n`,
    `${INBOUND},${INBOUND}`, INBOUND.toUpperCase(), INBOUND.replaceAll("-", "_"),
    INBOUND.replace(/^00/, "ff"), INBOUND.replace(/^00/, "01"),
    INBOUND.replace(TRACE, "0".repeat(32)), INBOUND.replace(PARENT, "0".repeat(16)),
    INBOUND.replace("4b", "4g"), INBOUND.replace("4b", "4\u00e9"), INBOUND.replace(/01$/, "0x"),
    INBOUND.replace(/01$/, "00"), [INBOUND], {}, 7,
  ];
  for (const header of rejected) {
    assert.equal(t.start("service.request", header), null, `admitted ${JSON.stringify(header)}`);
  }
  assert.equal(t.start("browser.action", INBOUND), null);
  assert.equal(t.start("service.work", { traceparent: INBOUND }), null, "forged parent span");
  assert.deepEqual(t.drain(), []);
  assert.equal(t.stats().allocated, 0);
});

check("denied_and_unsampled_publish_nothing", () => {
  for (const options of [{ granted: false }, { sampled: false }, { granted: false, sampled: false }]) {
    const t = tracer(options);
    assert.equal(t.start("browser.action", null), null);
    assert.equal(t.start("service.request", INBOUND), null);
    assert.deepEqual(t.drain(), []);
    assert.equal(t.stats().allocated, 0);
  }
});

check("close_once_for_each_outcome", () => {
  for (const status of ["ok", "error", "cancelled"]) {
    const t = tracer();
    const span = t.start("browser.action", null);
    assert.deepEqual(t.drain(), [], "an active span was published");
    assert.equal(span.end("unknown"), false);
    assert.equal(span.end(status), true);
    for (const again of ["ok", "error", "cancelled"]) assert.equal(span.end(again), false);
    assert.equal(span.event("done", { count: 1 }), false);
    assert.equal(t.start("service.work", span), null, "a closed span became a parent");
    const records = t.drain();
    assert.deepEqual(records.map((record) => [record.status, record.events]), [[status, []]]);
    assert.equal(span.end("ok"), false, "late completion after drain");
    assert.deepEqual(t.drain(), []);
  }
});

check("child_must_complete_first", () => {
  const t = tracer();
  const parent = t.start("service.request", INBOUND);
  const child = t.start("service.work", parent);
  assert.equal(parent.end("ok"), false);
  assert.deepEqual(t.drain(), []);
  assert.equal(parent.end("cancelled"), true);
  assert.equal(child.end("cancelled"), false);
  assert.equal(child.end("ok"), false);
  const records = t.drain();
  assert.deepEqual(records.map((record) => record.name), ["service.work", "service.request"]);
  assert.ok(records.every((record) => record.status === "cancelled"));
});

check("clock_callback_cannot_overfill_or_double_close", () => {
  let current;
  let calls = 0;
  const attempts = [];
  const t = tracer({ capacity: 1, now() {
    calls += 1;
    if (calls === 1) attempts.push(t.start("browser.action"));
    if (calls === 2) attempts.push(current.end("ok"));
    return 10n;
  }});
  current = t.start("browser.action");
  assert.equal(current.end("error"), true);
  assert.deepEqual(t.drain().map((record) => record.status), ["error"]);
  assert.equal(calls, 2);
  assert.deepEqual(attempts, [null, false]);
});

check("fields_are_closed_and_redacted", () => {
  const t = tracer();
  for (const name of ["browser.action ", "cookie", SECRET, "", null]) assert.equal(t.start(name, null), null);
  const span = t.start("browser.action", null);
  for (const name of ["cookie", SECRET, "", null]) assert.equal(span.event(name, { count: 1 }), false);
  for (const count of [1.5, NaN, "1", SECRET, undefined]) assert.equal(span.event("done", { count }), false);
  // Extra fields may be refused or dropped. They must never be published.
  span.event("accepted", { count: 1, cookie: SECRET, authorization: SECRET, body: SECRET });
  assert.equal(span.event("done", { count: 2 }), true);
  assert.equal(span.end("ok"), true);
  const text = JSON.stringify(t.drain());
  assert.ok(!text.includes(SECRET), "a sensitive value was published");
  assert.doesNotMatch(text, /cookie|authorization|body/i);
});

check("saturation_drops_and_recovers", () => {
  const t = tracer({ capacity: 2 });
  const span = t.start("browser.action", null);
  assert.equal(span.event("accepted", { count: 1 }), true);
  assert.deepEqual(t.stats(), { dropped: 0, allocated: 2 });
  assert.equal(span.event("done", { count: 1 }), false);
  assert.equal(t.start("service.work", span), null);
  assert.deepEqual(t.stats(), { dropped: 2, allocated: 2 });
  assert.equal(span.end("ok"), true, "saturation prevented a close");
  assert.deepEqual(t.drain().map((record) => record.events), [[{ name: "accepted", count: 1 }]]);
  const next = t.start("browser.action", null);
  assert.ok(next, "drain did not release capacity");
  assert.equal(next.end("ok"), true);
  assert.deepEqual(t.stats(), { dropped: 2, allocated: 3 });
});

check("application_failure_survives_sink_rejection", () => {
  const failure = new Error("selected failure");
  const broken = () => { throw new Error("sink failure"); };
  const sinks = {
    accepted: tracer(),
    denied: tracer({ granted: false }),
    saturated: tracer({ capacity: 1 }),
    random_throws: tracer({ random: broken }),
    random_zero: tracer({ random: (length) => new Uint8Array(length) }),
    clock_throws: tracer({ now: broken }),
  };
  for (const [name, t] of Object.entries(sinks)) {
    assert.throws(() => {
      const span = t.start("browser.action", null);
      try {
        span?.event("accepted", { count: 1 });
        throw failure;
      } catch (error) {
        span?.end("error");
        throw error;
      }
    }, (error) => error === failure, name);
    const expected = ["accepted", "saturated"].includes(name) ? ["error"] : [];
    assert.deepEqual(t.drain().map((record) => record.status), expected, name);
  }
  // The clock can also fail after a span was accepted.
  let fail = false;
  const time = clock();
  const t = tracer({ now: () => (fail ? broken() : time()) });
  const span = t.start("browser.action", null);
  fail = true;
  assert.doesNotThrow(() => span.end("error"));
});

// ------------------------------------------------------------------ cost

const WARMUP = 500;
const SAMPLES = 2000;
const HEAP_BATCHES = 20;
const HEAP_REQUESTS = 50;

const live = (options) => createTracer(api, {
  granted: true,
  sampled: true,
  capacity: 16,
  random: (length) => new Uint8Array(randomBytes(length)),
  now: () => process.hrtime.bigint(),
  ...options,
});
const modes = Object.entries({ on: {}, unsampled: { sampled: false }, denied: { granted: false } })
  .map(([name, options]) => ({
    name, browser: live(options), service: live(options), record: [], publish: [], bytes: [], heap: [],
  }));

function publish({ browser, service }) {
  const records = [...browser.drain(), ...service.drain()];
  return records.length === 0 ? "" : JSON.stringify(records);
}
const allocated = ({ browser, service }) => browser.stats().allocated + service.stats().allocated;
function summary(values) {
  const sorted = values.toSorted((left, right) => left - right);
  const at = (share) => sorted[Math.max(0, Math.ceil(sorted.length * share) - 1)];
  return { samples: sorted.length, p50: at(0.5), p95: at(0.95), p99: at(0.99), max: sorted.at(-1) };
}

for (let round = 0; round < WARMUP + SAMPLES; round += 1) {
  // Rotates the order so that no mode always runs first.
  for (let offset = 0; offset < modes.length; offset += 1) {
    const mode = modes[(round + offset) % modes.length];
    const before = allocated(mode);
    const start = process.hrtime.bigint();
    request(mode.browser, mode.service);
    const recorded = process.hrtime.bigint();
    const text = publish(mode);
    const end = process.hrtime.bigint();
    const active = mode.name === "on";
    assert.equal(allocated(mode) - before, active ? SPANS + EVENTS : 0, `${mode.name}: records`);
    assert.equal(text.length > 0, active, `${mode.name}: published bytes`);
    if (round < WARMUP) continue;
    mode.record.push(Number(recorded - start));
    mode.publish.push(Number(end - recorded));
    mode.bytes.push(Buffer.byteLength(text));
  }
}

// Counts short-lived objects too: a batch is discarded if a collection ran in it.
const control = { name: "control", heap: [] };
if (globalThis.gc) {
  let collections = 0;
  const observer = new PerformanceObserver((list) => { collections += list.getEntries().length; });
  observer.observe({ entryTypes: ["gc"] });
  const settle = async () => {
    for (let turn = 0; turn < 3; turn += 1) await new Promise(setImmediate);
  };
  for (let batch = 0; batch < HEAP_BATCHES; batch += 1) {
    for (const mode of [control, ...modes]) {
      globalThis.gc();
      await settle();
      collections = 0;
      const before = process.memoryUsage().heapUsed;
      for (let index = 0; index < HEAP_REQUESTS; index += 1) {
        if (mode === control) continue;
        request(mode.browser, mode.service);
        publish(mode);
      }
      const used = process.memoryUsage().heapUsed - before;
      await settle();
      if (collections === 0) mode.heap.push(used / HEAP_REQUESTS);
    }
  }
  observer.disconnect();
}
const heap = ({ heap: values }) => (values.length === 0 ? null : summary(values));

const size = (name, bytes) => ({ name, bytes: bytes.length, gzipBytes: gzipSync(bytes).length });
const report = {
  schema: "semaprax.checked-trace-check.v1",
  status: "passed",
  cases,
  environment: { node: process.version, platform: process.platform, arch: process.arch },
  artifacts: [
    ...["app.wasm", "semaprax.js", "semaprax.bindings.js"].map((name) => size(name, fs.readFileSync(file(name)))),
    size("trace.mjs", fs.readFileSync(new URL("./trace.mjs", import.meta.url))),
  ],
  cost: {
    unit: `one request: ${SPANS} spans and ${EVENTS} events when tracing is on`,
    warmup: WARMUP,
    modes: Object.fromEntries(modes.map((mode) => [mode.name, {
      recordNs: summary(mode.record),
      publishNs: summary(mode.publish),
      publishedBytes: summary(mode.bytes),
      propagatedHeaderBytes: mode.name === "on" ? INBOUND.length : 0,
      recordsPerRequest: mode.name === "on" ? SPANS + EVENTS : 0,
      heapBytesPerRequest: heap(mode),
    }])),
    heapControlBytesPerRequest: heap(control),
    heapNote: globalThis.gc
      ? `V8 heap growth over ${HEAP_REQUESTS} requests, with temporaries; batches with a collection are discarded; excludes Wasm and external memory`
      : "not measured, rerun with node --expose-gc",
  },
  nonclaims: [
    "both sides run in one process, so no browser, network or HTTP latency is included",
    "timings are local observations and have no pass threshold",
  ],
};
process.stdout.write(`${JSON.stringify(report, null, 2)}\n`);
