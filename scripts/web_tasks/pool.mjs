// Browser scheduler for one generated task scope. The public contract is in
// pool.d.ts. Every call owns its workers, so no result can cross generations.

import { PLAN } from "./manifest.mjs";

const MAX_WORKERS = 16;
const MAX_TASKS = 32;
const MAX_ARGS = 8;
const MAX_REVISION = 256;
const MAX_CODE = 64;
// Longest JSON spelling of a nonnegative finite double, rounded up.
const MAX_NUMBER = 25;
const I64_MIN = -(2n ** 63n);
const I64_MAX = 2n ** 63n - 1n;
const I64_TEXT = /^(?:0|-?[1-9][0-9]{0,18})$/;
const LANGUAGE_CODE = /^semaprax\.(?:arithmetic\.v1:[1-8]|contract\.v1:[12]|runtime\.v1:1)$/;

const MESSAGES = {
  "web_tasks.invalid_options": "task pool options are invalid",
  "web_tasks.invalid_plan": "generated task plan is invalid",
  "web_tasks.queue_limit": "queue capacity is below the task count",
  "web_tasks.memory_limit": "memory grant is below the worker reservation",
  "web_tasks.transfer_limit": "transfer grant is below the message bound",
  "web_tasks.unsupported": "module workers are unavailable",
  "web_tasks.cancelled": "task generation was cancelled",
  "web_tasks.navigated": "page navigation ended the task generation",
  "web_tasks.startup_failed": "a task worker failed to start",
  "web_tasks.worker_failed": "a task worker failed",
  "web_tasks.protocol": "a task worker sent an invalid message",
  "web_tasks.revision_mismatch": "a task worker has a different revision",
};

export class WebTaskError extends Error {
  constructor(code, taskIndex = null, metrics = null) {
    super(Object.hasOwn(MESSAGES, code) ? MESSAGES[code] : "checked task failed");
    this.name = "WebTaskError";
    this.code = code;
    this.taskIndex = taskIndex;
    this.metrics = metrics;
  }
}

const encoder = new TextEncoder();
const wireBytes = (message) => encoder.encode(JSON.stringify(message)).length;
const clock = () => performance.now();
const isRecord = (value) =>
  value !== null && typeof value === "object" && !Array.isArray(value);
const isPositive = (value) => Number.isSafeInteger(value) && value > 0;

function hasShape(value, keys) {
  return (
    isRecord(value) &&
    Object.keys(value).length === keys.length &&
    keys.every((key) => Object.hasOwn(value, key))
  );
}

function isI64(text) {
  if (typeof text !== "string" || !I64_TEXT.test(text)) return false;
  const value = BigInt(text);
  return value >= I64_MIN && value <= I64_MAX;
}

function isArgument(arg, slot) {
  if (hasShape(arg, ["constant"])) return isI64(arg.constant);
  return (
    hasShape(arg, ["task"]) &&
    Number.isInteger(arg.task) &&
    arg.task >= 0 &&
    arg.task < slot
  );
}

function checkPlan() {
  const valid =
    isRecord(PLAN) &&
    typeof PLAN.revision === "string" &&
    PLAN.revision.length > 0 &&
    PLAN.revision.length <= MAX_REVISION &&
    isPositive(PLAN.memoryBytes) &&
    Array.isArray(PLAN.tasks) &&
    PLAN.tasks.length > 0 &&
    PLAN.tasks.length <= MAX_TASKS &&
    Number.isInteger(PLAN.join) &&
    PLAN.join >= 0 &&
    PLAN.join < PLAN.tasks.length &&
    PLAN.tasks.every(
      (task, slot) =>
        isRecord(task) &&
        typeof task.name === "string" &&
        Array.isArray(task.args) &&
        task.args.length <= MAX_ARGS &&
        task.args.every((arg) => isArgument(arg, slot)),
    );
  if (!valid) throw new WebTaskError("web_tasks.invalid_plan");
}

function checkOptions(options) {
  const valid =
    isRecord(options) &&
    isPositive(options.workers) &&
    options.workers <= MAX_WORKERS &&
    isPositive(options.queueCapacity) &&
    isPositive(options.memoryBytes) &&
    isPositive(options.transferBytes) &&
    (options.signal === undefined ||
      (isRecord(options.signal) &&
        typeof options.signal.aborted === "boolean" &&
        typeof options.signal.addEventListener === "function" &&
        typeof options.signal.removeEventListener === "function"));
  if (!valid) throw new WebTaskError("web_tasks.invalid_options");
}

// Upper bound for every message of a valid generation. Dependencies use the
// longest i64. A failure with the longest code is the largest reply.
function transferBound(workerCount) {
  const { revision, tasks } = PLAN;
  let bytes = workerCount * wireBytes({ type: "ready", revision });
  tasks.forEach((task, slot) => {
    const args = task.args.map((arg) => arg.constant ?? String(I64_MIN));
    bytes += wireBytes({ type: "run", revision, slot, args });
    bytes += wireBytes({
      type: "failure",
      revision,
      slot,
      code: "x".repeat(MAX_CODE),
      begin: 0,
      end: 0,
    });
    bytes += 2 * (MAX_NUMBER - 1);
  });
  return bytes;
}

// Ends sort before starts at the same instant: touching spans do not overlap.
function measureOverlap(spans) {
  const edges = spans
    .filter(({ begin, end }) => end > begin)
    .flatMap(({ begin, end }) => [
      { at: begin, step: 1 },
      { at: end, step: -1 },
    ])
    .sort((a, b) => a.at - b.at || a.step - b.step);
  let active = 0;
  let previous = 0;
  let maxConcurrency = 0;
  let overlapMs = 0;
  for (const { at, step } of edges) {
    if (active > 1) overlapMs += at - previous;
    active += step;
    previous = at;
    maxConcurrency = Math.max(maxConcurrency, active);
  }
  return { overlapped: overlapMs > 0, overlapMs, maxConcurrency };
}

export async function runTasks(options) {
  if (!isRecord(options)) throw new WebTaskError("web_tasks.invalid_options");
  options = { workers: options.workers, queueCapacity: options.queueCapacity,
    memoryBytes: options.memoryBytes, transferBytes: options.transferBytes, signal: options.signal };
  checkOptions(options);
  checkPlan();
  // Copy the grants: the caller's object may change while workers run.
  const { workers, queueCapacity, memoryBytes, transferBytes, signal } = options;
  const workerCount = Math.min(workers, PLAN.tasks.length);
  if (queueCapacity < PLAN.tasks.length) {
    throw new WebTaskError("web_tasks.queue_limit");
  }
  if (workerCount * PLAN.memoryBytes > memoryBytes) {
    throw new WebTaskError("web_tasks.memory_limit");
  }
  if (transferBound(workerCount) > transferBytes) {
    throw new WebTaskError("web_tasks.transfer_limit");
  }
  if (signal?.aborted) throw new WebTaskError("web_tasks.cancelled");
  if (typeof Worker !== "function") {
    throw new WebTaskError("web_tasks.unsupported");
  }
  return new Promise((resolve, reject) => {
    runGeneration(workerCount, signal, resolve, reject);
  });
}

function runGeneration(workerCount, signal, resolve, reject) {
  const { revision, tasks, join } = PLAN;
  const started = clock();
  const pool = [];
  const values = new Array(tasks.length).fill(null);
  const claimed = new Array(tasks.length).fill(false);
  const spans = [];
  let readyCount = 0;
  let startupMs = null;
  let sentBytes = 0;
  let receivedBytes = 0;
  let dispatched = 0;
  let failure = null;
  let settled = false;

  function metrics() {
    return {
      workers: pool.length,
      tasksDispatched: dispatched,
      tasksCompleted: values.filter((value) => value !== null).length,
      reservedMemoryBytes: pool.length * PLAN.memoryBytes,
      sentBytes,
      receivedBytes,
      transferredBytes: sentBytes + receivedBytes,
      startupMs,
      totalMs: clock() - started,
      ...measureOverlap(spans),
    };
  }

  function close() {
    settled = true;
    signal?.removeEventListener("abort", onAbort);
    globalThis.removeEventListener?.("pagehide", onPageHide);
    for (const entry of pool) entry.worker.terminate();
  }

  function fail(code, taskIndex = null) {
    if (settled) return;
    close();
    reject(new WebTaskError(code, taskIndex, metrics()));
  }

  function onAbort() {
    fail("web_tasks.cancelled");
  }

  function onPageHide() {
    fail("web_tasks.navigated");
  }

  // The lowest failing slot wins. Later slots stop being eligible.
  function recordFailure(slot, code) {
    if (failure === null || slot < failure.slot) failure = { slot, code };
  }

  function nextReady(limit) {
    for (let slot = 0; slot < limit; slot += 1) {
      if (claimed[slot]) continue;
      const ready = tasks[slot].args.every(
        (arg) => arg.task === undefined || values[arg.task] !== null,
      );
      if (ready) return slot;
    }
    return -1;
  }

  function dispatch(entry, slot) {
    const args = tasks[slot].args.map((arg) =>
      arg.task === undefined ? arg.constant : values[arg.task],
    );
    const message = { type: "run", revision, slot, args };
    claimed[slot] = true;
    entry.slot = slot;
    // Worker clocks may round in different directions. Every reply that
    // arrived before this dispatch causally precedes this task.
    entry.after = Math.max(0, ...spans.map((span) => span.end));
    dispatched += 1;
    sentBytes += wireBytes(message);
    try {
      entry.worker.postMessage(message);
    } catch {
      fail("web_tasks.worker_failed", slot);
    }
  }

  function advance() {
    const limit = failure === null ? tasks.length : failure.slot;
    if (values.slice(0, limit).every((value) => value !== null)) {
      if (failure !== null) {
        fail(failure.code, failure.slot);
        return;
      }
      close();
      resolve({ value: BigInt(values[join]), metrics: metrics() });
      return;
    }
    for (const entry of pool) {
      if (entry.dead || entry.slot !== null) continue;
      const slot = nextReady(limit);
      if (slot < 0) break;
      dispatch(entry, slot);
      if (settled) return;
    }
    // Crashes can retire every worker before an earlier slot has run.
    if (failure !== null && pool.every((entry) => entry.dead)) {
      fail(failure.code, failure.slot);
    }
  }

  function onReady(entry, message) {
    if (entry.ready || !hasShape(message, ["type", "revision"])) {
      fail("web_tasks.protocol", entry.slot);
      return;
    }
    if (message.revision !== revision) {
      fail("web_tasks.revision_mismatch");
      return;
    }
    entry.ready = true;
    receivedBytes += wireBytes(message);
    readyCount += 1;
    // Check every worker's revision before any task starts.
    if (readyCount === workerCount) {
      startupMs = clock() - started;
      advance();
    }
  }

  function onReply(entry, message) {
    const succeeded = message.type === "result";
    const payload = succeeded ? "value" : "code";
    const slot = entry.slot;
    const wellFormed =
      hasShape(message, ["type", "revision", "slot", payload, "begin", "end"]) &&
      slot !== null &&
      message.slot === slot &&
      Number.isFinite(message.begin) &&
      Number.isFinite(message.end) &&
      message.begin >= 0 &&
      message.end >= message.begin &&
      (succeeded
        ? isI64(message.value)
        : typeof message.code === "string" && message.code.length <= MAX_CODE);
    if (!wellFormed) {
      fail("web_tasks.protocol", slot);
      return;
    }
    if (message.revision !== revision) {
      fail("web_tasks.revision_mismatch", slot);
      return;
    }
    receivedBytes += wireBytes(message);
    if (!succeeded && !LANGUAGE_CODE.test(message.code)) {
      fail(message.code === "wasm" ? "web_tasks.worker_failed" : "web_tasks.protocol", slot);
      return;
    }
    spans.push({ begin: Math.max(entry.after, message.begin), end: message.end });
    entry.slot = null;
    if (succeeded) values[slot] = message.value;
    else recordFailure(slot, message.code);
    advance();
  }

  function onMessage(entry, message) {
    if (settled || entry.dead) return;
    const type = isRecord(message) ? message.type : null;
    if (type === "failure" && !entry.ready && message.slot === -1) {
      fail(message.revision === revision ? "web_tasks.startup_failed" : "web_tasks.revision_mismatch");
    } else if (type === "ready") onReady(entry, message);
    else if (type === "result" || type === "failure") onReply(entry, message);
    else fail("web_tasks.protocol", entry.slot);
  }

  function onCrash(entry, event) {
    // Keep worker error text out of the page's global error reporting.
    event.preventDefault?.();
    if (settled || entry.dead) return;
    if (!entry.ready) {
      fail("web_tasks.startup_failed");
      return;
    }
    if (entry.slot === null) {
      fail("web_tasks.worker_failed");
      return;
    }
    entry.dead = true;
    entry.worker.terminate();
    recordFailure(entry.slot, "web_tasks.worker_failed");
    advance();
  }

  signal?.addEventListener("abort", onAbort, { once: true });
  globalThis.addEventListener?.("pagehide", onPageHide);
  try {
    for (let index = 0; index < workerCount; index += 1) {
      const worker = new Worker(new URL("./worker.mjs", import.meta.url), {
        type: "module",
        credentials: "omit",
      });
      const entry = { worker, ready: false, dead: false, slot: null };
      pool.push(entry);
      worker.addEventListener("message", (event) => onMessage(entry, event.data));
      worker.addEventListener("messageerror", () =>
        fail("web_tasks.protocol", entry.slot),
      );
      worker.addEventListener("error", (event) => onCrash(entry, event));
    }
  } catch {
    fail("web_tasks.startup_failed");
  }
}
