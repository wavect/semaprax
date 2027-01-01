// Trusted host state for examples/checked-trace.
//
// The checked Wasm functions admit every start, event, settlement and
// publication. This module holds the records, parses inbound trace context and
// reads the caller's clock and random source. Its caller decides the grant.

const SPANS = new Map([["browser.action", 1n], ["service.request", 2n], ["service.work", 3n]]);
const EVENTS = new Map([["accepted", 1n], ["done", 2n]]);
const STATUSES = new Map([["ok", 1n], ["error", 2n], ["cancelled", 3n]]);
const POLICY = ["event", "finish", "header", "order", "publish", "start"];

const NO_PARENT = 0n;
const REMOTE_PARENT = 4n;
const INVALID_PARENT = -1n;
const I64_MAX = 9223372036854775807n;
const encoder = new TextEncoder();

/**
 * Creates a bounded tracer. Only an incompatible `api` throws here. Afterwards
 * no method throws: a refusal is null or false, so tracing cannot replace the
 * application's own failure.
 */
export function createTracer(api, { granted, sampled, capacity, random, now }) {
  const policy = Object.fromEntries(POLICY.map((name) => {
    const run = api?.functions?.[`trace.${name}`];
    if (typeof run !== "function") throw new TypeError(`checked trace export missing: ${name}`);
    return [name, run];
  }));
  const allow = granted === true;
  const sample = sampled === true;
  // The checked policy refuses a zero capacity and anything above its maximum.
  const limit = Number.isSafeInteger(capacity) && capacity > 0 ? BigInt(capacity) : 0n;

  const spans = new WeakMap();
  const heldIds = new Set();
  // A host clock, entropy callback or event getter can call back into
  // this tracer. No second mutation may interleave with admission.
  let busy = false;
  function exclusive(operation, refused) {
    if (busy) return refused;
    busy = true;
    try {
      return operation();
    } finally {
      busy = false;
    }
  }

  let finished = [];
  let used = 0;
  let dropped = 0;
  let allocated = 0;
  let latest = 0n;

  function hold() {
    used += 1;
    allocated += 1;
  }

  /** Reads a caller-supplied clock. Returns null unless it is a usable i64. */
  function readTime() {
    try {
      const value = now();
      if (typeof value !== "bigint" || value < 0n || value > I64_MAX) return null;
      if (value > latest) latest = value;
      return latest;
    } catch {
      return null;
    }
  }

  function randomId(length) {
    const bytes = random(length);
    if (!(bytes instanceof Uint8Array) || bytes.length !== length) return null;
    if (bytes.every((byte) => byte === 0)) return null;
    return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
  }

  /** Describes an untrusted parent without copying anything else from it. */
  function readParent(parent) {
    const invalid = { code: INVALID_PARENT, open: false, sampled: true };
    if (parent === null) return { code: NO_PARENT, open: false, sampled: true };
    if (typeof parent === "string") {
      if (parent.length !== 55) return invalid;
      if (policy.header(encoder.encode(parent)) !== true) return invalid;
      return {
        code: REMOTE_PARENT,
        open: false,
        sampled: (Number.parseInt(parent.slice(53), 16) & 1) === 1,
        traceId: parent.slice(3, 35),
        spanId: parent.slice(36, 52),
      };
    }
    // Only this tracer's own handles resolve. Lookalike objects do not.
    const state = spans.get(parent);
    if (state === undefined) return invalid;
    return {
      code: state.kind, open: state.open, sampled: true,
      traceId: state.traceId, spanId: state.spanId, state,
    };
  }

  function admitSpan(name, parentInput) {
    const kind = SPANS.get(name) ?? 0n;
    const parent = readParent(parentInput);
    const action = policy.start(
      allow, sample && parent.sampled, kind, parent.code, parent.open, BigInt(used), limit,
    );
    if (action !== 0n) return null;

    // Refused starts read neither the random source nor the clock.
    const traceId = parent.traceId ?? randomId(16);
    const spanId = randomId(8);
    const started = readTime();
    if (traceId === null || spanId === null || started === null) return null;
    if (spanId === parent.spanId || heldIds.has(spanId)) return null;

    const state = {
      kind, name, traceId, spanId, parentSpanId: parent.spanId ?? null, parent: parent.state ?? null,
      started, ended: null, status: null, open: true, children: new Set(), events: [],
    };
    const span = Object.freeze({
      traceparent: `00-${traceId}-${spanId}-01`,
      event: (eventName, fields) => exclusive(() => recordEvent(state, eventName, fields), false),
      end: (status) => exclusive(() => endSpan(state, status), false),
    });
    spans.set(span, state);
    heldIds.add(spanId);
    if (state.parent !== null) state.parent.children.add(state);
    hold();
    return span;
  }

  function recordEvent(state, name, fields) {
    try {
      // `count` is the only field read. Every other field is left behind.
      const count = fields?.count;
      const kind = EVENTS.get(name) ?? 0n;
      if (Number.isSafeInteger(count)
        && policy.event(allow, state.open, kind, BigInt(count), BigInt(used), limit) === 0n) {
        state.events.push({ name, count });
        hold();
        return true;
      }
    } catch {
      // A failed decision drops the event like a refusal does.
    }
    dropped += 1;
    return false;
  }

  function endSpan(state, status) {
    // Successful parents wait for their children. On cancellation or
    // failure, settle pending descendants inside out without recursion.
    if (status === "cancelled" || status === "error") {
      const pending = [state];
      for (const span of pending) {
        for (const child of span.children) pending.push(child);
      }
      while (pending.length > 1) {
        if (!close(pending.pop(), "cancelled")) return false;
      }
    }
    return close(state, status);
  }

  function close(state, status) {
    try {
      if (!state.open) return false;
      // A failed or backward clock must not keep a span open.
      const observed = readTime() ?? latest;
      const ended = observed < state.started ? state.started : observed;
      const code = STATUSES.get(status) ?? 0n;
      const action = policy.finish(
        state.open, BigInt(state.children.size), code, state.started, ended,
      );
      if (action !== 0n) return false;
      state.open = false;
      state.ended = ended;
      state.status = status;
      if (state.parent !== null) state.parent.children.delete(state);
      // Release the ancestor chain. The record keeps only its parent's ID.
      state.parent = null;
      finished.push(state);
      return true;
    } catch {
      return false;
    }
  }

  function start(name, parent = null) {
    try {
      const span = exclusive(() => admitSpan(name, parent), null);
      if (span !== null) return span;
    } catch {
      // A failed decision or random source drops the span.
    }
    dropped += 1;
    return null;
  }

  /** Returns finished spans, children before parents, and frees their capacity. */
  function drain() {
    const records = [];
    const kept = [];
    for (const state of finished) {
      let admitted = false;
      try {
        admitted = policy.publish(allow, state.open, STATUSES.get(state.status)) === true;
      } catch {
        // Keep the record. It still counts against the capacity.
      }
      if (!admitted) {
        kept.push(state);
        continue;
      }
      used -= 1 + state.events.length;
      heldIds.delete(state.spanId);
      records.push({
        traceId: state.traceId,
        spanId: state.spanId,
        parentSpanId: state.parentSpanId,
        name: state.name,
        startTimeUnixNano: state.started.toString(),
        endTimeUnixNano: state.ended.toString(),
        status: state.status,
        events: state.events.map(({ name, count }) => ({ name, count })),
      });
    }
    finished = kept;
    return records;
  }

  // The checked order application supplies command IDs. The same sink checks
  // its authority, topology and capacity as it would for any other caller.
  const commands = [null, "browser.action", "service.request", "service.work", "accepted", "done"];
  function order(phase, parent, fields, success = true) {
    try {
      const command = commands[policy.order(allow, phase, success)];
      if (SPANS.has(command)) return start(command, parent);
      if (EVENTS.has(command) && spans.has(parent)) return parent.event(command, fields);
    } catch {
      // Malformed application commands cannot emit a record.
    }
    return null;
  }

  return Object.freeze({ start, order, drain: () => exclusive(drain, []), stats: () => ({ dropped, allocated }) });
}
