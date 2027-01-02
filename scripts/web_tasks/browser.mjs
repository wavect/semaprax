// Focused real-Chromium validation of two generated browser task apps.
//   node browser.mjs <success dir> <failure dir> <expected decimal> [playwright package] [chromium executable]
// Each directory holds the generated pool.mjs, worker.mjs, manifest.mjs and
// bytes.mjs. The success plan needs at least four tasks, including two
// independent loops long enough to overlap and to receive input. In the failure
// plan, task 0 divides by zero and task 1 also fails, both with constant inputs.
// <expected decimal> must come from the interpreter for the same source.
//
// Everything runs on one loopback origin and nothing is downloaded. One JSON
// report goes to stdout. Times are reported, never compared with a threshold.
// WATCHDOG_MS only turns a hang into a failure.
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import { createRequire } from "node:module";
import path from "node:path";
import { promisify } from "node:util";

const [successDir, failureDir, expected, playwright, executable] = process.argv.slice(2);
if (!successDir || !failureDir || !/^(?:0|-?[1-9][0-9]{0,18})$/.test(expected ?? "")) {
  console.error("usage: node browser.mjs <success dir> <failure dir> <expected decimal> [playwright package] [chromium executable]");
  process.exit(2);
}

const WATCHDOG_MS = 60_000;
const REPEATS = 10;
const MAX_ATTEMPTS = 10;
const MAX_WORKERS = 4;
const DIVISION_BY_ZERO = "semaprax.arithmetic.v1:4";
const CRASH_TEXT = "injected worker crash";
const STALE_REVISION = "stale-revision-for-browser-test";

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
async function within(promise, label) {
  let timer;
  const late = new Promise((_, reject) => {
    timer = setTimeout(() => reject(new Error(`watchdog expired: ${label}`)), WATCHDOG_MS);
  });
  try {
    return await Promise.race([promise, late]);
  } finally {
    clearTimeout(timer);
  }
}
function summary(values) {
  if (values.length === 0) return null;
  const sorted = [...values].sort((a, b) => a - b);
  const at = (fraction) => sorted[Math.min(sorted.length - 1, Math.ceil(fraction * sorted.length) - 1)];
  return { samples: sorted.length, min: sorted[0], median: at(0.5), p95: at(0.95), max: sorted.at(-1) };
}

// ------------------------------------------------------------------ page

// Serialized into each driver.js. It must not use anything from this module.
async function pageDriver() {
  const state = document.querySelector("#state");
  try {
    const NativeWorker = globalThis.Worker;
    const encoder = new TextEncoder();
    const wireBytes = (value) => encoder.encode(JSON.stringify(value)).length;
    const absolute = (time) => performance.timeOrigin + time;
    const live = new Set();
    const inflight = new Map();
    const inputs = [];
    const longTasks = [];
    let created = 0;
    let hold = null;
    let seen = null;
    let watchers = [];
    let controller = null;
    let pending = null;
    let cancelledWith = null;

    const resetSeen = () => {
      seen = { sentBytes: 0, receivedBytes: 0, runs: [], replies: [] };
    };
    resetSeen();

    // Observes the pool from outside, so its own metrics can be checked.
    class ObservedWorker extends NativeWorker {
      constructor(...args) {
        super(...args);
        this.testId = created;
        created += 1;
        live.add(this);
      }
      postMessage(message) {
        super.postMessage(message);
        seen.sentBytes += wireBytes(message);
        seen.runs.push({ slot: message.slot, args: message.args,
          priorReplies: seen.replies.length });
        inflight.set(message.slot, performance.now());
        watchers = watchers.filter((watcher) => {
          if (watcher.slot !== message.slot) return true;
          watcher.resolve(true);
          return false;
        });
      }
      terminate() {
        super.terminate();
        live.delete(this);
      }
      addEventListener(type, listener, options) {
        if (type !== "message") {
          super.addEventListener(type, listener, options);
          return;
        }
        super.addEventListener("message", (event) => {
          const { data } = event;
          const deliver = () => {
            seen.receivedBytes += wireBytes(data);
            if (data.type !== "ready") {
              inflight.delete(data.slot);
              seen.replies.push({ ...data, worker: this.testId });
            }
            listener.call(this, event);
          };
          if (hold && !hold.released && data.slot === hold.slot) {
            hold.deliver = deliver;
            return;
          }
          deliver();
          if (hold && !hold.released && data.slot === hold.until) {
            hold.released = true;
            hold.deliver?.();
          }
        }, options);
      }
    }
    globalThis.Worker = ObservedWorker;

    const [{ runTasks, WebTaskError }, { PLAN }] = await Promise.all([
      import("./pool.mjs"),
      import("./manifest.mjs"),
    ]);

    if (PerformanceObserver.supportedEntryTypes.includes("longtask")) {
      new PerformanceObserver((list) => {
        for (const { startTime, duration } of list.getEntries()) longTasks.push({ startTime, duration });
      }).observe({ type: "longtask" });
    }

    function onInput(event) {
      const handled = performance.now();
      const entry = {
        type: event.type,
        trusted: event.isTrusted,
        handledAt: absolute(handled),
        delayMs: handled - event.timeStamp,
        frameMs: null,
      };
      inputs.push(entry);
      document.querySelector("#count").textContent = String(inputs.length);
      requestAnimationFrame(() => { entry.frameMs = performance.now() - event.timeStamp; });
    }
    document.querySelector("#press").addEventListener("click", onInput);
    document.addEventListener("keydown", onInput);
    document.querySelector("#cancel").addEventListener("click", (event) => {
      cancelledWith = {
        trusted: event.isTrusted,
        slots: [...inflight].map(([slot, since]) => ({ slot, sinceDispatchMs: performance.now() - since })),
      };
      controller?.abort();
    });

    // Resolves to the longest delay between timer turns on the main thread.
    function watchMainThread() {
      let previous = performance.now();
      let longest = 0;
      let stopped = false;
      const tick = () => {
        const now = performance.now();
        longest = Math.max(longest, now - previous);
        previous = now;
        if (!stopped) setTimeout(tick, 0);
      };
      setTimeout(tick, 0);
      return () => {
        stopped = true;
        return Math.max(longest, performance.now() - previous);
      };
    }

    async function outcome(options) {
      try {
        const { value, metrics } = await runTasks(options);
        return { value: value.toString(), bigint: typeof value === "bigint", metrics };
      } catch (error) {
        return {
          error: {
            typed: error instanceof WebTaskError,
            code: error?.code ?? String(error),
            taskIndex: error?.taskIndex ?? null,
          },
          metrics: error?.metrics ?? null,
        };
      }
    }

    async function execute({ options, abortFirst, withoutWorker, holdReply }) {
      resetSeen();
      inflight.clear();
      cancelledWith = null;
      hold = holdReply ? { ...holdReply, released: false, deliver: null } : null;
      controller = new AbortController();
      if (abortFirst) controller.abort();
      const before = created;
      const startedAt = performance.now();
      const stopWatching = watchMainThread();
      let result;
      if (withoutWorker) globalThis.Worker = undefined;
      try {
        result = await outcome({ ...options, signal: controller.signal });
      } finally {
        globalThis.Worker = ObservedWorker;
      }
      const liveAtSettle = live.size;
      const maxMainThreadGapMs = stopWatching();
      for (const watcher of watchers) watcher.resolve(false);
      watchers = [];
      inflight.clear();
      // The only record that survives a navigation. It is written during pagehide.
      sessionStorage.setItem("outcome", result.error?.code ?? "completed");
      return {
        ...result, seen, startedAt, liveAtSettle, maxMainThreadGapMs, cancelledWith,
        workersCreated: created - before,
      };
    }

    // Talks to the generated worker directly, without the pool.
    async function probe(message) {
      const worker = new NativeWorker("./worker.mjs", { type: "module" });
      const next = () => new Promise((resolve, reject) => {
        worker.onmessage = ({ data }) => resolve(data);
        worker.onerror = (event) => {
          event.preventDefault();
          reject(new Error("the probed worker failed"));
        };
      });
      try {
        const ready = await next();
        if (ready.type !== "ready") return ready;
        const reply = next();
        worker.postMessage(message);
        return await reply;
      } finally {
        worker.terminate();
      }
    }

    globalThis.taskTest = {
      plan: JSON.parse(JSON.stringify(PLAN)),
      driverReadyMs: performance.now(),
      isolated: globalThis.crossOriginIsolated,
      start(spec) { pending = execute(spec); },
      finish: () => pending,
      whenDispatched: (slot) => (inflight.has(slot)
        ? Promise.resolve(true)
        : new Promise((resolve) => { watchers.push({ slot, resolve }); })),
      async pair(options) {
        resetSeen();
        hold = null;
        const before = created;
        const results = await Promise.all([outcome(options), outcome(options)]);
        inflight.clear();
        return { results, workersCreated: created - before, liveAtSettle: live.size };
      },
      probe,
      takeInputs: () => inputs.splice(0),
      async longTasksSince(time) {
        // Entries arrive in a later task than the work they describe.
        await new Promise((resolve) => requestAnimationFrame(() => setTimeout(resolve, 100)));
        return longTasks.filter((entry) => entry.startTime >= time);
      },
    };
    state.textContent = "ready";
  } catch (error) {
    state.textContent = `failed: ${error}`;
  }
}

const PAGE = `<!doctype html><html lang="en"><meta charset="utf-8"><title>Web tasks</title>
<link rel="icon" href="data:,"><p id="state">loading</p>
<button id="press" type="button">Press</button> <button id="cancel" type="button">Cancel</button>
<output id="count">0</output><script type="module" src="./driver.js"></script></html>\n`;

// ---------------------------------------------------------------- server

const JS = "text/javascript; charset=utf-8";
const HTML = "text/html; charset=utf-8";
// Also sent with worker scripts, so neither side can open a connection.
const POLICY = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; img-src data:; connect-src 'none'; base-uri 'none'";
const MODULES = ["pool.mjs", "worker.mjs", "manifest.mjs", "bytes.mjs"];
const files = new Map([
  ["/away", [HTML, Buffer.from("<!doctype html><title>Away</title><link rel=\"icon\" href=\"data:,\"><p>Away</p>\n")]],
]);
const unexpectedRequests = [];

/** Serves one generated app under a prefix. `changes` replaces or removes modules. */
function mount(prefix, directory, changes = {}) {
  files.set(`/${prefix}/`, [HTML, Buffer.from(PAGE)]);
  files.set(`/${prefix}/driver.js`, [JS, Buffer.from(`(${pageDriver})();\n`)]);
  const sources = Object.fromEntries(MODULES.map((name) =>
    [name, fs.readFileSync(path.join(path.resolve(directory), name))]));
  for (const [name, source] of Object.entries({ ...sources, ...changes })) {
    if (source !== null) files.set(`/${prefix}/${name}`, [JS, Buffer.from(source)]);
  }
}

function serve(request, response) {
  const file = request.method === "GET" ? files.get(request.url) : undefined;
  if (!file) {
    // The missing worker is the injected startup failure.
    if (request.url !== "/missing/worker.mjs") unexpectedRequests.push(`${request.method} ${request.url}`);
    response.writeHead(404).end();
    return;
  }
  response.writeHead(200, {
    "cache-control": "no-store",
    "content-length": file[1].length,
    "content-security-policy": POLICY,
    "content-type": file[0],
    "x-content-type-options": "nosniff",
  });
  response.end(file[1]);
}

// ----------------------------------------------------------------- cases

const report = {
  schema: "semaprax.web-tasks-browser-test.v1",
  status: "failed",
  evidence: "local headless Chromium on a loopback origin",
  nonclaims: [
    "the queue reserves the full graph before startup, with no external submissions",
    "the expected result is supplied by the caller, and this script does not run the interpreter",
    "no other browser engine, physical device or hosted deployment was tested",
    "message bytes are UTF-8 JSON sizes, not structured-clone sizes",
    "the injected crash happens after the Wasm call and before its reply, not inside a Wasm instruction",
    "times and memory are observations of one machine, not limits",
  ],
  cases: [],
};
let current = "setup";
let browser = null;
let context = null;
let server = null;
let origin = null;
const pageErrors = [];
const record = (name, details = {}) => report.cases.push({ name, ...details });

async function openPage(prefix) {
  const page = await context.newPage();
  page.setDefaultTimeout(WATCHDOG_MS);
  page.on("pageerror", (error) => {
    if (!(prefix === "crash" && error.message.includes(CRASH_TEXT))) {
      pageErrors.push(`${current}: ${error.message}`);
    }
  });
  page.on("request", (request) => {
    const url = new URL(request.url());
    if (url.protocol !== "data:" && url.origin !== origin) {
      pageErrors.push(`${current}: request left loopback: ${url.origin}`);
    }
  });
  await visit(page, prefix);
  return page;
}
async function visit(page, prefix) {
  await page.goto(`${origin}/${prefix}/`);
  const state = page.locator("#state");
  await state.filter({ hasText: /^(ready|failed)/ }).waitFor();
  assert.equal(await state.textContent(), "ready");
}

const start = (page, spec) => page.evaluate((value) => globalThis.taskTest.start(value), spec);
const finish = (page) => within(page.evaluate(() => globalThis.taskTest.finish()), current);
const planOf = (page) => page.evaluate(() => globalThis.taskTest.plan);
async function centre(page, selector) {
  const box = await page.locator(selector).boundingBox();
  assert.ok(box, `${selector} is not visible`);
  return [box.x + box.width / 2, box.y + box.height / 2];
}

/** Waits until Chromium itself reports no dedicated worker for this page. */
async function workersGone(page) {
  const began = performance.now();
  while (page.workers().length > 0) {
    assert.ok(performance.now() - began < WATCHDOG_MS, `${current}: a worker is still alive`);
    await sleep(5);
  }
  return performance.now() - began;
}

function grants(plan, workers = Math.min(MAX_WORKERS, plan.tasks.length)) {
  return {
    workers,
    queueCapacity: plan.tasks.length,
    memoryBytes: Math.max(1, workers * plan.memoryBytes),
    transferBytes: 1 << 20,
  };
}

async function generation(page, spec) {
  await start(page, spec);
  const run = await finish(page);
  assert.equal(run.liveAtSettle, 0, `${current}: settled before terminating every worker`);
  run.cleanupMs = await workersGone(page);
  return run;
}

function overlappingPairs(seen) {
  const replies = seen.replies.map((reply) => {
    const { priorReplies } = seen.runs.find((run) => run.slot === reply.slot);
    const earlier = seen.replies.slice(0, priorReplies).map((prior) => prior.end);
    return { ...reply, begin: Math.max(reply.begin, ...earlier) };
  });
  const pairs = [];
  replies.forEach((left, index) => {
    for (const right of replies.slice(index + 1)) {
      if (left.begin < right.end && right.begin < left.end && left.begin < left.end && right.begin < right.end) {
        pairs.push([left.slot, right.slot].sort((a, b) => a - b));
      }
    }
  });
  return pairs;
}

/** Checks a completed generation against the plan and the observed messages. */
function checkSuccess(run, plan, workers) {
  assert.equal(run.error, undefined, `${current}: ${JSON.stringify(run.error)}`);
  assert.equal(run.value, expected, `${current}: result`);
  assert.equal(run.bigint, true, `${current}: result type`);
  const { metrics, seen } = run;
  const count = plan.tasks.length;
  const results = new Map(seen.replies.map((reply) => [reply.slot, reply.value]));
  assert.ok(seen.replies.every((reply) => reply.type === "result" && reply.revision === plan.revision));
  assert.deepEqual([seen.runs.length, seen.replies.length, results.size], [count, count, count], `${current}: each task runs once`);
  for (const { slot, args } of seen.runs) {
    assert.deepEqual(args, plan.tasks[slot].args.map((arg) => arg.constant ?? results.get(arg.task)), `${current}: task ${slot} inputs`);
  }
  assert.equal(results.get(plan.join), expected, `${current}: joined task`);
  assert.deepEqual(
    [metrics.workers, run.workersCreated, metrics.tasksDispatched, metrics.tasksCompleted],
    [workers, workers, count, count],
    `${current}: counts`,
  );
  assert.deepEqual(
    [metrics.sentBytes, metrics.receivedBytes, metrics.transferredBytes],
    [seen.sentBytes, seen.receivedBytes, seen.sentBytes + seen.receivedBytes],
    `${current}: message bytes`,
  );
  assert.ok(metrics.startupMs !== null && metrics.startupMs <= metrics.totalMs);
  assert.equal(metrics.overlapped, overlappingPairs(seen).length > 0, `${current}: reported overlap`);
  return [...results].sort(([a], [b]) => a - b).map(([, value]) => value);
}

function checkFailure(run, code, taskIndex) {
  assert.deepEqual(run.error, { typed: true, code, taskIndex }, current);
  assert.equal(run.value, undefined, `${current}: a failed run returned a value`);
}

async function successCases(page, plan) {
  const options = grants(plan);
  const runs = [];
  let results = null;
  current = "repeated_generations";
  for (let index = 0; index < REPEATS; index += 1) {
    const run = await generation(page, { options });
    const values = checkSuccess(run, plan, options.workers);
    results ??= values;
    assert.deepEqual(values, results, "a task result changed between generations");
    assert.equal(run.metrics.sentBytes, runs[0]?.metrics.sentBytes ?? run.metrics.sentBytes);
    runs.push(run);
  }
  const overlapped = runs.filter((run) => run.metrics.overlapped);
  assert.ok(overlapped.length > 0, "no generation ran two tasks at the same time");
  const pairs = new Set(runs.flatMap((run) => overlappingPairs(run.seen).map(String)));
  assert.ok(pairs.has("0,1"), "the two independent countdown tasks never overlapped");
  for (const pair of pairs) {
    const [before, after] = pair.split(",").map(Number);
    assert.ok(!plan.tasks[after].args.some((arg) => arg.task === before),
      "a task cannot overlap its prerequisite");
  }
  record(current, {
    generations: REPEATS, value: expected, workers: options.workers,
    overlappedGenerations: overlapped.length,
    overlappedTaskPairs: [...pairs].map((pair) => pair.split(",").map(Number)),
    maxConcurrency: Math.max(...runs.map((run) => run.metrics.maxConcurrency)),
    overlapMs: summary(runs.map((run) => run.metrics.overlapMs)),
  });
  const first = runs[0].metrics;
  const later = runs.slice(1);
  report.latency = {
    driverReadyMs: await page.evaluate(() => globalThis.taskTest.driverReadyMs),
    firstStartupMs: first.startupMs,
    firstTotalMs: first.totalMs,
    repeatStartupMs: summary(later.map((run) => run.metrics.startupMs)),
    repeatTotalMs: summary(later.map((run) => run.metrics.totalMs)),
    afterStartupMs: summary(later.map((run) => run.metrics.totalMs - run.metrics.startupMs)),
    workerCleanupObservedMs: summary(runs.map((run) => run.cleanupMs)),
    note: "every generation starts new workers, so repeats include worker startup",
  };
  report.messageBytes = {
    sent: first.sentBytes,
    received: summary(runs.map((run) => run.metrics.receivedBytes)),
    note: "replies carry timestamps, so their size varies",
  };
  const longest = [...runs[0].seen.replies].sort((a, b) => (b.end - b.begin) - (a.end - a.begin))[0].slot;

  current = "one_worker";
  const serial = await generation(page, { options: grants(plan, 1) });
  assert.deepEqual(checkSuccess(serial, plan, 1), results, "one worker changed a task result");
  assert.ok(!serial.metrics.overlapped && serial.metrics.maxConcurrency <= 1, "one worker reported overlap");
  report.latency.oneWorkerTotalMs = serial.metrics.totalMs;
  record(current, { value: serial.value, overlapped: false });

  current = "two_generations_at_once";
  const both = await within(page.evaluate((value) => globalThis.taskTest.pair(value), options), current);
  assert.deepEqual(both.results.map((run) => run.value), [expected, expected]);
  assert.deepEqual([both.workersCreated, both.liveAtSettle], [2 * options.workers, 0]);
  await workersGone(page);
  record(current, { values: [expected, expected] });
  return longest;
}

async function inputCase(page, plan) {
  current = "input_during_work";
  const options = grants(plan);
  const press = await centre(page, "#press");
  const during = [];
  const gaps = [];
  const blocked = [];
  let sent = 0;
  let handled = 0;
  let attempts = 0;
  let peakWorkers = 0;
  await page.evaluate(() => { globalThis.taskTest.takeInputs(); });
  const both = () => ["click", "keydown"].every((type) => during.some((input) => input.type === type));
  while (attempts < MAX_ATTEMPTS && !both()) {
    attempts += 1;
    await start(page, { options });
    let settled = false;
    const result = finish(page).finally(() => { settled = true; });
    result.catch(() => {}); // Awaited below, after the input loop.
    while (!settled) {
      await page.mouse.click(...press);
      await page.keyboard.press("a");
      sent += 2;
      // Leave room for the timer and rendering queues between input pairs.
      await new Promise((resolve) => setTimeout(resolve, 2));
      peakWorkers = Math.max(peakWorkers, page.workers().length);
    }
    const run = await result;
    checkSuccess(run, plan, options.workers);
    await workersGone(page);
    gaps.push(run.maxMainThreadGapMs);
    blocked.push(...await page.evaluate((time) => globalThis.taskTest.longTasksSince(time), run.startedAt));
    const inputs = await page.evaluate(() => globalThis.taskTest.takeInputs());
    handled += inputs.length;
    assert.ok(inputs.every((input) => input.trusted), "an input was not a real browser event");
    // The handler must run while a worker reports that it was inside a task.
    during.push(...inputs.filter((input) =>
      run.seen.replies.some((reply) => reply.begin < input.handledAt && input.handledAt < reply.end)));
  }
  assert.equal(handled, sent, "the page lost an input");
  assert.ok(both(), "no click and key press were handled while a task was running; use longer loops");
  assert.ok(peakWorkers > 0, "Chromium never reported a worker, so the cleanup checks prove nothing");
  report.input = {
    attempts, sent, handledDuringTask: during.length, peakWorkersObserved: peakWorkers,
    handlerDelayMs: summary(during.map((input) => input.delayMs)),
    nextFrameMs: summary(during.flatMap((input) => (input.frameMs === null ? [] : [input.frameMs]))),
    maxMainThreadGapMs: summary(gaps),
    longTasks: { count: blocked.length, longestMs: blocked.length ? Math.max(...blocked.map((entry) => entry.duration)) : 0 },
    note: "timer gaps include browser timer clamping, and long tasks start at 50 ms",
  };
  record(current, { handledDuringTask: during.length });
}

async function refusalCases(page, plan) {
  const options = grants(plan);
  const cases = [
    ["queue_saturated", "web_tasks.queue_limit", { options: { ...options, queueCapacity: plan.tasks.length - 1 } }],
    ["transfer_limit", "web_tasks.transfer_limit", { options: { ...options, transferBytes: 1 } }],
    ["missing_worker_grant", "web_tasks.invalid_options", { options: { ...options, workers: 0 } }],
    ["cancelled_before_start", "web_tasks.cancelled", { options, abortFirst: true }],
    ["workers_unavailable", "web_tasks.unsupported", { options, withoutWorker: true }],
  ];
  if (plan.memoryBytes > 1) {
    cases.push(["memory_limit", "web_tasks.memory_limit", { options: { ...options, memoryBytes: 1 } }]);
  } else {
    report.notExercised = ["web_tasks.memory_limit: the plan reserves no Wasm memory"];
  }
  for (const [name, code, spec] of cases) {
    current = name;
    const run = await generation(page, spec);
    checkFailure(run, code, null);
    assert.deepEqual([run.workersCreated, run.metrics], [0, null], `${name}: refused after starting work`);
    record(name, { code, workersCreated: 0 });
  }
  current = "run_after_refusals";
  checkSuccess(await generation(page, { options }), plan, options.workers);
  record(current, { value: expected });
}

async function cancelCase(page, plan, slot) {
  current = "cancel_during_task";
  const options = grants(plan);
  const cancel = await centre(page, "#cancel");
  for (let attempt = 1; attempt <= MAX_ATTEMPTS; attempt += 1) {
    await start(page, { options });
    await within(page.evaluate((value) => globalThis.taskTest.whenDispatched(value), slot), current);
    await page.mouse.click(...cancel);
    const run = await finish(page);
    assert.equal(run.liveAtSettle, 0);
    const cleanupMs = await workersGone(page);
    const running = run.cancelledWith?.slots.find((entry) => entry.slot === slot);
    if (!run.error || !running) {
      // The task finished before the click. Its outcome must still be valid.
      if (run.error) checkFailure(run, "web_tasks.cancelled", null);
      else checkSuccess(run, plan, options.workers);
      continue;
    }
    checkFailure(run, "web_tasks.cancelled", null);
    assert.equal(run.cancelledWith.trusted, true);
    assert.ok(run.metrics.tasksCompleted < plan.tasks.length);
    // A new generation must not see anything from the cancelled one.
    checkSuccess(await generation(page, { options }), plan, options.workers);
    record(current, {
      code: run.error.code, attempts: attempt, interruptedTask: slot,
      sinceDispatchMs: running.sinceDispatchMs, tasksCompleted: run.metrics.tasksCompleted,
      workerCleanupObservedMs: cleanupMs, nextGeneration: expected,
    });
    return;
  }
  assert.fail("every task finished before it could be cancelled; use longer loops");
}

async function navigationCase(page, plan, slot) {
  current = "navigation_during_task";
  const options = grants(plan);
  for (let attempt = 1; attempt <= MAX_ATTEMPTS; attempt += 1) {
    await page.evaluate(() => sessionStorage.removeItem("outcome"));
    await start(page, { options });
    await within(page.evaluate((value) => globalThis.taskTest.whenDispatched(value), slot), current);
    await page.goto(`${origin}/away`);
    const code = await page.evaluate(() => sessionStorage.getItem("outcome"));
    const cleanupMs = await workersGone(page);
    await visit(page, "success");
    if (code === "completed") continue;
    assert.equal(code, "web_tasks.navigated", "outcome recorded during pagehide");
    checkSuccess(await generation(page, { options }), plan, options.workers);
    record(current, { code, attempts: attempt, workerCleanupObservedMs: cleanupMs, afterReturn: expected });
    return;
  }
  assert.fail("every generation finished before navigation; use longer loops");
}

async function crashCase(successPage, plan, slot) {
  current = "worker_crash_during_task";
  const original = fs.readFileSync(path.join(path.resolve(successDir), "worker.mjs"), "utf8");
  // Runs the real task, then fails to reply. The error escapes the handler.
  mount("crash", successDir, {
    "worker.mjs": `${original}
const checkedHandler = self.onmessage;
self.onmessage = (event) => {
  if (event.data.slot === ${slot}) self.postMessage = () => { throw new Error("${CRASH_TEXT}"); };
  checkedHandler(event);
};
`,
  });
  const page = await openPage("crash");
  const options = grants(plan);
  for (let index = 0; index < 2; index += 1) {
    const run = await generation(page, { options });
    checkFailure(run, "web_tasks.worker_failed", slot);
    assert.ok(run.seen.runs.some((entry) => entry.slot === slot), "the crashing task never started");
    assert.ok(run.seen.replies.every((reply) => reply.slot !== slot), "the crashed task replied");
  }
  await page.close();
  checkSuccess(await generation(successPage, { options }), plan, options.workers);
  record(current, { code: "web_tasks.worker_failed", taskIndex: slot, generations: 2, otherPageAfter: expected });
}

async function startupCases(plan) {
  const original = fs.readFileSync(path.join(path.resolve(successDir), "worker.mjs"), "utf8");
  const stale = original.replaceAll("./manifest.mjs", "./stale-manifest.mjs");
  assert.notEqual(stale, original, "worker.mjs does not import ./manifest.mjs");
  mount("stale", successDir, {
    "worker.mjs": stale,
    "stale-manifest.mjs": `import { PLAN as CURRENT } from "./manifest.mjs";
export const PLAN = Object.freeze({ ...CURRENT, revision: "${STALE_REVISION}" });
`,
  });
  mount("missing", successDir, { "worker.mjs": null });
  mount("corrupt", successDir, {
    "bytes.mjs": fs.readFileSync(path.join(successDir, "bytes.mjs"), "utf8") + "\nWASM[0] ^= 1;\n",
  });
  for (const [name, prefix, code] of [
    ["stale_worker_revision", "stale", "web_tasks.revision_mismatch"],
    ["wrong_module_digest", "corrupt", "web_tasks.startup_failed"],
    ["worker_script_missing", "missing", "web_tasks.startup_failed"],
  ]) {
    current = name;
    const page = await openPage(prefix);
    const run = await generation(page, { options: grants(plan) });
    checkFailure(run, code, null);
    assert.deepEqual([run.metrics.tasksDispatched, run.seen.runs.length], [0, 0], `${name}: a task started`);
    await page.close();
    record(name, { code, tasksDispatched: 0 });
  }
}

const probe = (page, message) =>
  within(page.evaluate((value) => globalThis.taskTest.probe(value), message), current);

async function failureCases() {
  current = "failure_plan";
  const page = await openPage("failure");
  const plan = await planOf(page);
  assert.ok(plan.tasks.length >= 2, "the failure plan needs two tasks");
  const codes = [];
  for (const slot of [0, 1]) {
    const args = plan.tasks[slot].args.map((arg) => arg.constant);
    assert.ok(args.every((arg) => arg !== undefined), `failure task ${slot} must use constants`);
    const message = { type: "run", revision: plan.revision, slot, args };
    const reply = await probe(page, message);
    assert.deepEqual([reply.type, reply.slot, reply.revision], ["failure", slot, plan.revision], `failure task ${slot} must fail`);
    assert.match(reply.code, /^semaprax\./, `failure task ${slot} must fail a language check`);
    codes.push(reply.code);
  }
  assert.equal(codes[0], DIVISION_BY_ZERO, "failure task 0 must divide by zero");
  record("each_task_fails_alone", { codes });

  const runs = [
    ["first_failure_selected", { options: grants(plan) }],
    ["first_failure_with_one_worker", { options: grants(plan, 1) }],
    // Holds task 0's reply in the page until task 1's failure was delivered.
    ["later_failure_arrives_first", { options: grants(plan, 2), holdReply: { slot: 0, until: 1 } }],
  ];
  for (const [name, spec] of runs) {
    current = name;
    for (let index = 0; index < 3; index += 1) {
      const run = await generation(page, spec);
      checkFailure(run, DIVISION_BY_ZERO, 0);
      if (spec.holdReply) {
        const order = run.seen.replies.map((reply) => reply.slot).filter((slot) => slot < 2);
        assert.deepEqual(order, [1, 0], "the later failure was not delivered first");
      }
    }
    record(name, { code: DIVISION_BY_ZERO, taskIndex: 0, generations: 3 });
  }
  await page.close();
}

async function wrongRequestRevision(page, plan) {
  current = "stale_request_revision";
  const slot = plan.tasks.findIndex((task) => task.args.every((arg) => arg.constant !== undefined));
  assert.ok(slot >= 0, "the plan has no independent task");
  const reply = await probe(page, {
    type: "run", revision: STALE_REVISION, slot, args: plan.tasks[slot].args.map((arg) => arg.constant),
  });
  assert.deepEqual([reply.type, reply.code, reply.value], ["failure", "protocol", undefined]);
  await workersGone(page);
  record(current, { code: reply.code });
}

/** Samples resident memory of this browser's renderers, where workers also live. */
async function memoryCase(page, plan) {
  current = "peak_memory";
  const unavailable = (reason) => { report.memory = { peakRendererRssKiB: null, reason }; };
  if (process.platform === "win32") {
    unavailable("ps is not available");
    return;
  }
  const run = promisify(execFile);
  const session = await browser.newBrowserCDPSession();
  const sample = async () => {
    const { processInfo } = await session.send("SystemInfo.getProcessInfo");
    const ids = processInfo.filter((entry) => entry.type === "renderer").map((entry) => entry.id);
    const { stdout } = await run("ps", ["-o", "rss=", "-p", ids.join(",")]);
    const total = stdout.trim().split(/\s+/).reduce((sum, value) => sum + Number(value), 0);
    if (!(total > 0)) throw new Error("no renderer memory was reported");
    return total;
  };
  let before;
  try {
    before = await sample();
  } catch (error) {
    unavailable(String(error.message));
    await session.detach();
    return;
  }
  let peak = before;
  let samples = 1;
  let failedSamples = 0;
  const options = grants(plan);
  for (let index = 0; index < 3; index += 1) {
    await start(page, { options });
    let settled = false;
    const result = finish(page).finally(() => { settled = true; });
    result.catch(() => {}); // Awaited below, after sampling.
    while (!settled) {
      try {
        peak = Math.max(peak, await sample());
        samples += 1;
      } catch {
        // A renderer can exit between the two queries.
        failedSamples += 1;
      }
      await sleep(5);
    }
    checkSuccess(await result, plan, options.workers);
    await workersGone(page);
  }
  await session.detach();
  report.memory = {
    idleRendererRssKiB: before, peakRendererRssKiB: peak, samples, failedSamples,
    reservedModuleBytes: options.workers * plan.memoryBytes,
    note: "sampled sum over all renderer processes, so a short peak can be missed and shared pages count more than once",
  };
}

// ------------------------------------------------------------------ main

try {
  const require = createRequire(import.meta.url);
  const { chromium } = playwright
    ? require(path.resolve(playwright))
    : createRequire(new URL("../../platform-tests/webapp-browser-v1/package.json", import.meta.url))("@playwright/test");
  mount("success", successDir);
  mount("failure", failureDir);
  server = http.createServer(serve);
  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", resolve);
  });
  origin = `http://127.0.0.1:${server.address().port}`;
  browser = await chromium.launch({
    headless: true, ...(executable && { executablePath: path.resolve(executable) }),
  });
  report.browser = `Chromium ${browser.version()}`;
  report.host = { platform: process.platform, arch: process.arch, node: process.version };
  context = await browser.newContext();

  const page = await openPage("success");
  const plan = await planOf(page);
  assert.ok(plan.tasks.length >= 4, "the success plan needs at least four tasks");
  assert.equal(await page.evaluate(() => globalThis.taskTest.isolated), false, "the page could share memory");
  report.host.hardwareConcurrency = await page.evaluate(() => navigator.hardwareConcurrency);
  report.plan = {
    revision: plan.revision, wasmSha256: plan.wasmSha256, tasks: plan.tasks.length,
    join: plan.join, memoryBytesPerWorker: plan.memoryBytes,
  };

  const longest = await successCases(page, plan);
  await inputCase(page, plan);
  await refusalCases(page, plan);
  await cancelCase(page, plan, longest);
  await wrongRequestRevision(page, plan);
  await navigationCase(page, plan, longest);
  await crashCase(page, plan, longest);
  await startupCases(plan);
  await failureCases();
  await memoryCase(page, plan);

  current = "final_checks";
  assert.equal(page.workers().length, 0);
  assert.deepEqual(unexpectedRequests, []);
  assert.deepEqual(pageErrors, []);
  report.status = "passed";
} catch (error) {
  report.failure = { case: current, message: String(error?.stack ?? error), pageErrors, unexpectedRequests };
  process.exitCode = 1;
} finally {
  await browser?.close().catch(() => {});
  if (server) {
    await new Promise((resolve) => {
      server.close(resolve);
      server.closeAllConnections();
    });
  }
  process.stdout.write(`${JSON.stringify(report, null, 2)}\n`);
}
