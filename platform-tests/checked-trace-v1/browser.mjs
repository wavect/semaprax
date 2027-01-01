// Follows one request from a real Chromium click through a loopback Node service.
//   node browser.mjs <generated npm dir> <playwright package> [chromium executable]
// Both ends run trace.mjs over the same checked Wasm bytes. Each publishes to a
// separate loopback collector, and consumer.mjs reads the collected bytes in its
// own process. Nothing is downloaded. One JSON report goes to stdout.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { createTracer } from "./trace.mjs";

const [packageDir, playwright, executable] = process.argv.slice(2);
if (!packageDir || !playwright) {
  console.error("usage: node browser.mjs <generated npm dir> <playwright package> [chromium executable]");
  process.exit(2);
}

const TIMEOUT_MS = 10_000;
const MAX_BODY_BYTES = 4096;
const ITEMS = ["first", "second"];
const ON = { granted: true, sampled: true, capacity: 16 };
const ACCEPTED = { status: 200, body: "{\"accepted\":2}" };
const secret = (label) => `${label}-${randomBytes(16).toString("hex")}`;
const secrets = { cookie: secret("cookie"), credential: secret("credential"), body: secret("body") };
const consumerPath = fileURLToPath(new URL("./consumer.mjs", import.meta.url));

function deferred() {
  let resolve;
  const promise = new Promise((done) => { resolve = done; });
  return { promise, resolve };
}
async function within(promise, label) {
  let timer;
  const late = new Promise((_, reject) => {
    timer = setTimeout(() => reject(new Error(`timed out: ${label}`)), TIMEOUT_MS);
  });
  try {
    return await Promise.race([promise, late]);
  } finally {
    clearTimeout(timer);
  }
}
async function listen(handler) {
  const server = http.createServer((request, response) => {
    handler(request, response).catch((error) => {
      hostErrors.push(String(error.stack ?? error));
      response.destroy();
    });
  });
  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", resolve);
  });
  return {
    origin: `http://127.0.0.1:${server.address().port}`,
    stop: () => new Promise((resolve) => {
      server.close(resolve);
      server.closeAllConnections();
    }),
  };
}
const hostErrors = [];

// ------------------------------------------------------ shared with the page

// Serialized into /driver.js as well. It must not use anything from this module.
// A seed gives repeatable IDs and times. null uses the real generator and clock.
function traceInputs(seed) {
  if (seed === null) {
    return {
      random: (size) => crypto.getRandomValues(new Uint8Array(size)),
      now: () => BigInt(Math.trunc((performance.timeOrigin + performance.now()) * 1000)) * 1000n,
    };
  }
  let state = seed >>> 0;
  let time = 1_800_000_000_000_000_000n;
  return {
    random: (size) => Uint8Array.from({ length: size }, () => {
      state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
      return state >>> 24;
    }),
    now: () => { time += 1000n; return time; },
  };
}

// Serialized into /driver.js. Publication can fail without changing the caller's result.
async function publish(tracer, origin) {
  const records = tracer.drain();
  if (records.length === 0) return "empty";
  try {
    const response = await fetch(`${origin}/v1/traces`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(records),
      credentials: "omit",
      referrerPolicy: "no-referrer",
      redirect: "error",
    });
    return response.ok ? "published" : "rejected";
  } catch {
    return "rejected";
  }
}

// Serialized into /driver.js.
async function pageDriver() {
  const state = document.querySelector("#state");
  try {
    const [{ createTracer }, bindings] = await Promise.all([
      import("/trace.mjs"),
      import("/generated/semaprax.bindings.js"),
    ]);
    const wasm = await (await fetch("/generated/app.wasm")).arrayBuffer();
    const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", wasm));
    const wasmSha256 = [...digest].map((byte) => byte.toString(16).padStart(2, "0")).join("");
    const api = await bindings.default(new Uint8Array(wasm));
    const controller = new AbortController();
    let spec = null;
    let finish;
    const result = new Promise((resolve) => { finish = resolve; });

    async function act() {
      const tracer = createTracer(api, { ...spec.trace, ...traceInputs(spec.seed) });
      const span = tracer.order(1n, null);
      const headers = { authorization: `Bearer ${spec.credential}`, "content-type": "application/json" };
      if (span) headers.traceparent = span.traceparent;
      let app;
      let status;
      try {
        const response = await fetch("/orders", {
          method: "POST", headers, body: spec.body, signal: controller.signal,
        });
        app = { status: response.status, body: await response.text() };
        status = response.ok ? "ok" : "error";
      } catch (error) {
        app = { status: null, body: error.name };
        status = controller.signal.aborted ? "cancelled" : "error";
      }
      tracer.order(5n, span, { count: 1 }, status === "ok");
      const ends = span ? [span.end(status), span.end("ok")] : null;
      state.textContent = `settled: ${app.status ?? app.body}`;
      const published = await publish(tracer, spec.collector);
      const { dropped, allocated } = tracer.stats();
      finish({
        app, ends, published, wasmSha256,
        traceparent: span?.traceparent ?? null,
        stats: { dropped: Number(dropped), allocated: Number(allocated) },
      });
    }
    document.querySelector("#send").onclick = act;
    document.querySelector("#cancel").onclick = () => controller.abort();
    globalThis.traceTest = { prepare: (value) => { spec = value; }, result: () => result };
    state.textContent = "ready";
  } catch (error) {
    state.textContent = `failed: ${error}`;
  }
}

const PAGE = `<!doctype html><html lang="en"><meta charset="utf-8"><title>Checked trace</title>
<link rel="icon" href="data:,"><p id="state">loading</p>
<button id="send" type="button">Send order</button><button id="cancel" type="button">Cancel</button>
<script type="module" src="/driver.js"></script></html>\n`;

// --------------------------------------------------------------- service

const JS = "text/javascript; charset=utf-8";
const generatedPath = (name) => path.join(path.resolve(packageDir), name);
const wasmBytes = fs.readFileSync(generatedPath("app.wasm"));
const files = new Map([
  ["/", ["text/html; charset=utf-8", Buffer.from(PAGE)]],
  ["/driver.js", [JS, Buffer.from(`${traceInputs}\n${publish}\n(${pageDriver})();\n`)]],
  ["/trace.mjs", [JS, fs.readFileSync(new URL("./trace.mjs", import.meta.url))]],
  ["/generated/semaprax.bindings.js", [JS, fs.readFileSync(generatedPath("semaprax.bindings.js"))]],
  ["/generated/semaprax.js", [JS, fs.readFileSync(generatedPath("semaprax.js"))]],
  ["/generated/app.wasm", ["application/wasm", wasmBytes]],
]);

let run = null;
async function prepareService({ service = ON, seed = null, hold = false, fail = false, collectorStatus = 204 }) {
  const api = await bindings.default(new Uint8Array(wasmBytes));
  run = {
    tracer: createTracer(api, { ...service, ...traceInputs(seed) }),
    hold, fail, collectorStatus,
    batches: [], ends: null, late: null, hostileEvent: null, traceparent: null,
    received: deferred(), closed: deferred(), release: deferred(), done: deferred(),
  };
  return run;
}

async function readBody(request) {
  const chunks = [];
  let size = 0;
  for await (const chunk of request) {
    size += chunk.length;
    assert.ok(size <= MAX_BODY_BYTES, "request body limit");
    chunks.push(chunk);
  }
  return Buffer.concat(chunks).toString("utf8");
}

async function serveOrder(request, response) {
  const active = run;
  const { tracer } = active;
  const header = request.headers.traceparent;
  active.traceparent = header ?? null;
  // This service continues a caller's trace and never starts one of its own.
  const span = header === undefined ? null : tracer.order(2n, header);
  const work = span && tracer.order(3n, span);
  const end = (status) => {
    const first = [work?.end(status), span?.end(status)];
    return { first, again: [work?.end("ok"), span?.end("ok")] };
  };
  response.on("close", () => {
    active.ends ??= end("cancelled");
    active.closed.resolve();
  });

  const text = await readBody(request);
  // Proves that the service held all three secrets while it was tracing.
  assert.equal(request.headers.cookie, `session=${secrets.cookie}`);
  assert.equal(request.headers.authorization, `Bearer ${secrets.credential}`);
  const order = JSON.parse(text);
  assert.equal(order.note, secrets.body);
  tracer.order(4n, work, { count: order.items.length });
  // A careless call site. The sink must not keep anything except the count.
  active.hostileEvent = tracer.order(5n, work, {
    count: 1, cookie: request.headers.cookie, authorization: request.headers.authorization, body: text,
  }) ?? null;
  active.received.resolve();

  if (active.hold) {
    await active.release.promise;
    active.late = [tracer.order(5n, work, { count: 1 }), work?.end("ok"), span?.end("ok")];
  } else {
    const [status, body] = active.fail
      ? [422, "{\"error\":\"order_refused\"}"]
      : [200, JSON.stringify({ accepted: order.items.length })];
    active.ends = end(active.fail ? "error" : "ok");
    response.writeHead(status, { "content-type": "application/json", "cache-control": "no-store" });
    response.end(body);
  }
  const published = await publish(tracer, collector.origin);
  const { dropped, allocated } = tracer.stats();
  active.done.resolve({ published, stats: { dropped: Number(dropped), allocated: Number(allocated) } });
}

async function serveApp(request, response) {
  if (request.method === "POST" && request.url === "/orders") {
    await serveOrder(request, response);
    return;
  }
  const file = request.method === "GET" ? files.get(request.url) : undefined;
  if (!file) {
    response.writeHead(404).end();
    return;
  }
  response.writeHead(200, {
    "cache-control": "no-store",
    "content-length": file[1].length,
    "content-type": file[0],
    "x-content-type-options": "nosniff",
  });
  response.end(file[1]);
}

// ------------------------------------------------------------- collector

const collectorLog = [];
async function serveCollector(request, response) {
  const active = run;
  const cors = request.headers.origin === app.origin
    ? { "access-control-allow-origin": app.origin, vary: "origin" }
    : {};
  const body = await readBody(request);
  collectorLog.push(JSON.stringify(request.headers), body);
  assert.equal(request.url, "/v1/traces");
  if (request.method === "OPTIONS") {
    response.writeHead(204, {
      ...cors, "access-control-allow-headers": "content-type", "access-control-allow-methods": "POST",
    }).end();
    return;
  }
  assert.equal(request.method, "POST");
  for (const name of ["cookie", "authorization", "referer"]) {
    assert.equal(request.headers[name], undefined, `${name} reached the collector`);
  }
  active.batches.push({ source: request.headers.origin === app.origin ? "browser" : "service", body });
  response.writeHead(active.collectorStatus, cors).end();
}

// Browser and service batches race, so order them by source for a stable input.
const collected = (active) => [...active.batches]
  .sort((left, right) => left.source.localeCompare(right.source))
  .map(({ body }) => body);

function consume(bodies, { remoteParent = false } = {}) {
  const child = spawnSync(process.execPath, [consumerPath, ...(remoteParent ? ["--remote-parent"] : [])], {
    input: bodies.map((body) => `${body}\n`).join(""), encoding: "utf8", timeout: TIMEOUT_MS,
  });
  if (child.error) throw child.error;
  return { code: child.status, error: child.stderr.trim(), tree: child.status === 0 ? JSON.parse(child.stdout) : null };
}

/** Flattens the single expected trace to ["name:status", ...], root first. */
function chain(tree) {
  if (tree.traces.length === 0) return [];
  assert.equal(tree.traces.length, 1, "expected one trace");
  const names = [];
  let span = tree.traces[0].root;
  while (span) {
    names.push(`${span.name}:${span.status}`);
    assert.ok(span.children.length <= 1, "expected one child");
    [span] = span.children;
  }
  return names;
}

// ----------------------------------------------------------------- cases

const report = {
  schema: "semaprax.checked-trace-browser-test.v1",
  status: "failed",
  evidence: "local Chromium and a loopback Node service",
  nonclaims: [
    "no hosted collector, remote network or production service was tested",
    "the Node service is a fixture, not the native reference service host",
    "cost with tracing on and off is not measured by this script",
  ],
  cases: [],
};
let bindings = null;
let browser = null;
let context = null;
let app = null;
let collector = null;
let current = "setup";
const pageErrors = [];
const orderBody = JSON.stringify({ items: ITEMS, note: secrets.body });

function finishCase(active, served, expected, options) {
  const bodies = collected(active);
  const read = consume(bodies, options);
  assert.equal(read.code, 0, read.error);
  assert.deepEqual(chain(read.tree), expected, `${current}: trace`);
  return { bodies, tree: read.tree, served };
}

async function browserCase(name, options) {
  const { trace = ON, seed = null, hold = false, appResult = ACCEPTED, expected } = options;
  current = name;
  const active = await prepareService({ ...options, seed: seed === null ? null : seed + 1 });
  const page = await context.newPage();
  page.setDefaultTimeout(TIMEOUT_MS);
  page.on("pageerror", (error) => pageErrors.push(`${name}: ${error.message}`));
  await page.goto(`${app.origin}/`);
  const state = page.locator("#state");
  await state.filter({ hasText: /^(ready|failed)/ }).waitFor();
  assert.equal(await state.textContent(), "ready");
  await page.evaluate((value) => globalThis.traceTest.prepare(value), {
    trace, seed, credential: secrets.credential, body: orderBody, collector: collector.origin,
  });
  await page.getByRole("button", { name: "Send order" }).click();
  if (hold) {
    await within(active.received.promise, `${name}: request`);
    await page.getByRole("button", { name: "Cancel" }).click();
    await within(active.closed.promise, `${name}: disconnect`);
    active.release.resolve();
  }
  const client = await within(page.evaluate(() => globalThis.traceTest.result()), `${name}: page`);
  const served = await within(active.done.promise, `${name}: service`);
  await page.close();

  assert.deepEqual(client.app, appResult, `${name}: application result`);
  assert.equal(client.wasmSha256, report.wasmSha256, `${name}: Wasm bytes differ`);
  assert.equal(active.traceparent, client.traceparent, `${name}: propagated context`);
  if (client.ends) assert.deepEqual(client.ends, [true, false], `${name}: browser span closes once`);
  const closes = active.ends.first.flatMap((value, index) =>
    (value === undefined ? [] : [[value, active.ends.again[index]]]));
  assert.ok(closes.every(([first, again]) => first === true && again === false), `${name}: service spans close once`);
  const outcome = finishCase(active, served, expected);
  report.cases.push({
    name, application: client.app, trace: expected,
    collectorPosts: active.batches.length,
    publishedBytes: outcome.bodies.reduce((total, body) => total + Buffer.byteLength(body), 0),
    browser: { published: client.published, ...client.stats },
    service: { published: served.published, ...served.stats },
  });
  return { ...outcome, client, active };
}

/** Sends a caller-supplied header, which browser code would not normally produce. */
async function headerCase(name, traceparent, expected = []) {
  current = name;
  const active = await prepareService({});
  const result = await within(new Promise((resolve, reject) => {
    const request = http.request(`${app.origin}/orders`, {
      method: "POST",
      headers: {
        cookie: `session=${secrets.cookie}`,
        authorization: `Bearer ${secrets.credential}`,
        "content-type": "application/json",
        traceparent,
      },
    }, async (response) => {
      try {
        resolve({ status: response.statusCode, body: await readBody(response) });
      } catch (error) {
        reject(error);
      }
    });
    request.on("error", reject);
    request.end(orderBody);
  }), name);
  const served = await within(active.done.promise, `${name}: service`);
  assert.deepEqual(result, ACCEPTED, `${name}: application result`);
  const outcome = finishCase(active, served, expected, { remoteParent: true });
  assert.equal(active.batches.length, expected.length === 0 ? 0 : 1, `${name}: collector posts`);
  report.cases.push({
    name, application: result, trace: expected, collectorPosts: active.batches.length,
    service: { published: served.published, ...served.stats },
  });
  return outcome;
}

const FULL = ["browser.action:ok", "service.request:ok", "service.work:ok"];

async function correlatedCases() {
  const first = await browserCase("correlated", { seed: 7, expected: FULL });
  const { root, traceId } = first.tree.traces[0];
  const [request] = root.children;
  const [work] = request.children;
  assert.equal(first.client.traceparent, `00-${traceId}-${root.spanId}-01`);
  assert.deepEqual(root.events, [{ name: "done", count: 1 }]);
  // The sink may refuse the careless event or keep its count, but must say which.
  assert.deepEqual(work.events, [
    { name: "accepted", count: ITEMS.length },
    ...(first.active.hostileEvent ? [{ name: "done", count: 1 }] : []),
  ]);
  report.correlatedTrace = first.tree;
  report.carelessEventKept = first.active.hostileEvent;

  const replay = await browserCase("deterministic_replay", { seed: 7, expected: FULL });
  assert.deepEqual(replay.bodies, first.bodies, "replay changed the published bytes");

  const live = await browserCase("live_ids_and_clock", { expected: FULL });
  assert.notEqual(live.tree.traces[0].traceId, traceId);
  return first.bodies;
}

async function outcomeCases() {
  await browserCase("service_failure", {
    fail: true,
    appResult: { status: 422, body: "{\"error\":\"order_refused\"}" },
    expected: ["browser.action:error", "service.request:error", "service.work:error"],
  });
  const cancelled = await browserCase("cancel_then_late_completion", {
    hold: true,
    appResult: { status: null, body: "AbortError" },
    expected: ["browser.action:cancelled", "service.request:cancelled", "service.work:cancelled"],
  });
  assert.deepEqual(cancelled.active.late, [false, false, false], "late completion changed a closed span");

  const rejected = await browserCase("collector_rejects", { collectorStatus: 503, expected: FULL });
  assert.deepEqual([rejected.client.published, rejected.served.published], ["rejected", "rejected"]);

  const saturated = await browserCase("service_queue_saturated", {
    service: { ...ON, capacity: 1 }, expected: FULL.slice(0, 2),
  });
  assert.ok(saturated.served.stats.dropped >= 1, "saturation was not counted");
  assert.equal(saturated.served.stats.allocated, 1);
}

async function refusedCases() {
  const denied = { ...ON, granted: false };
  const both = await browserCase("denied_grant", { trace: denied, service: denied, expected: [] });
  assert.equal(both.active.batches.length, 0, "a denied grant published");
  assert.deepEqual([both.client.stats.allocated, both.served.stats.allocated], [0, 0]);
  assert.equal(both.client.traceparent, null);

  // The browser still sends a valid header here, so only the grant stops the service.
  const service = await browserCase("denied_service_grant", { service: denied, expected: FULL.slice(0, 1) });
  assert.deepEqual(service.active.batches.map(({ source }) => source), ["browser"]);
  assert.equal(service.served.stats.allocated, 0);

  const unsampled = await browserCase("unsampled", { trace: { ...ON, sampled: false }, expected: [] });
  assert.equal(unsampled.active.batches.length, 0, "an unsampled action published");
}

async function inboundCases() {
  const traceId = "4bf92f3577b34da6a3ce929d0e0e4736";
  const parentId = "00f067aa0ba902b7";
  const valid = `00-${traceId}-${parentId}-01`;
  // Control: the same request with a good header is traced.
  const control = await headerCase("external_context", valid, FULL.slice(1));
  assert.equal(control.tree.traces[0].traceId, traceId);
  assert.equal(control.tree.traces[0].root.parentSpanId, parentId);
  for (const [name, header] of [
    ["empty_context", ""],
    ["truncated_context", valid.slice(0, -1)],
    ["trailing_context", `${valid}-00`],
    ["uppercase_context", valid.toUpperCase()],
    ["non_hex_context", valid.replace("4bf9", "4bg9")],
    ["zero_trace_id", `00-${"0".repeat(32)}-${parentId}-01`],
    ["zero_parent_id", `00-${traceId}-${"0".repeat(16)}-01`],
    ["forbidden_version", `ff${valid.slice(2)}`],
    ["duplicate_context", [valid, valid]],
    ["caller_not_sampled", `${valid.slice(0, -2)}00`],
  ]) await headerCase(name, header);
}

/** The reader must refuse altered copies of a batch that it just accepted. */
function consumerControls(bodies) {
  current = "consumer_controls";
  const altered = (change) => {
    const batches = bodies.map((body) => JSON.parse(body));
    change(batches, batches.flat());
    return batches.map((batch) => JSON.stringify(batch));
  };
  const named = (spans, name) => spans.find((span) => span.name === name);
  const controls = {
    extra_span_field: altered((_, spans) => { spans[0].cookie = "x"; }),
    extra_event_field: altered((_, spans) => { named(spans, "service.work").events[0].body = "x"; }),
    missing_parent: altered((batches) => { batches.shift(); }),
    wrong_trace: altered((_, spans) => { named(spans, "service.request").traceId = "1".repeat(32); }),
    skipped_parent: altered((_, spans) => {
      named(spans, "service.work").parentSpanId = named(spans, "browser.action").spanId;
    }),
    published_twice: [...bodies, bodies[0]],
  };
  for (const [name, input] of Object.entries(controls)) {
    const { code, error } = consume(input);
    assert.equal(code, 1, `consumer accepted ${name}`);
    assert.match(error, /^trace refused: /);
  }
  report.consumerRefusals = Object.keys(controls);
}

// ------------------------------------------------------------------ main

try {
  const { chromium } = createRequire(import.meta.url)(path.resolve(playwright));
  bindings = await import(pathToFileURL(generatedPath("semaprax.bindings.js")));
  report.wasmSha256 = createHash("sha256").update(wasmBytes).digest("hex");
  app = await listen(serveApp);
  collector = await listen(serveCollector);
  browser = await chromium.launch({
    headless: true, ...(executable && { executablePath: path.resolve(executable) }),
  });
  report.browser = `Chromium ${browser.version()}`;
  context = await browser.newContext();
  // Cookies ignore ports, so this one would reach the collector if publication sent any.
  await context.addCookies([{ name: "session", value: secrets.cookie, url: app.origin, httpOnly: true }]);

  const bodies = await correlatedCases();
  await outcomeCases();
  await refusedCases();
  await inboundCases();
  consumerControls(bodies);

  current = "final_checks";
  assert.deepEqual(hostErrors, []);
  assert.deepEqual(pageErrors, []);
  const exposed = JSON.stringify([collectorLog, report]);
  for (const [name, value] of Object.entries(secrets)) {
    assert.ok(!exposed.includes(value), `${name} secret reached the collector or report`);
  }
  report.status = "passed";
} catch (error) {
  report.failure = { case: current, message: String(error?.stack ?? error), hostErrors, pageErrors };
  process.exitCode = 1;
} finally {
  await browser?.close().catch(() => {});
  await Promise.allSettled([app, collector].map((server) => server?.stop()));
  let text = JSON.stringify(report, null, 2);
  for (const value of Object.values(secrets)) text = text.replaceAll(value, "[redacted]");
  process.stdout.write(`${text}\n`);
}
