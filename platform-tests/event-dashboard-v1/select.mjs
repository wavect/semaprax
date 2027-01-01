// Trusted Node host for examples/event-dashboard.
//
// The checked Wasm functions choose the next source, validate and score each
// event and decide when to stop. This module owns what they cannot: grants,
// waiting, cancellation, deadlines and resource release. It opens nothing
// itself. Each caller-supplied stream keeps its own highWaterMark, and at most
// one byte per source is held here, so an unread stream applies backpressure.

import { Readable } from "node:stream";

const TAGS = Object.freeze(["terminal", "child", "socket"]);
const STOPS = [null, "quit", "eof", "budget"];
const MAX_EVENTS = 4096;
const MAX_TIMER_MS = 2147483647;

const grants = new WeakMap();
const grantedStreams = new WeakSet();

const turn = () => new Promise((resolve) => setImmediate(resolve));

function requireThat(condition, message) {
  if (!condition) throw new TypeError(`event dashboard: ${message}`);
}

function isPausedBinary(stream) {
  return stream instanceof Readable
    && !stream.readableObjectMode
    && stream.readableEncoding === null
    && stream.readableFlowing !== true
    && stream.listenerCount("data") === 0
    && stream.listenerCount("readable") === 0;
}

/**
 * Grants one stream for one `select` call. `close` must release the resource
 * behind it, and settle only once that is done. The stream is destroyed right
 * after `close` is called, so `close` may wait for a child's "close" event.
 */
export function grant(tag, readable, close) {
  requireThat(TAGS.includes(tag), "unknown tag");
  requireThat(isPausedBinary(readable), "a paused binary Readable is required");
  requireThat(typeof close === "function", "close must be a function");
  requireThat(!grantedStreams.has(readable), "the stream is already granted");
  const handle = Object.freeze({});
  grantedStreams.add(readable);
  grants.set(handle, { tag, readable, close, status: "granted", stop: null });
  return handle;
}

/**
 * Withdraws a grant. An unused resource stays with the caller. Revoking a
 * handle in use stops that run as "denied" and releases all its resources.
 * Returns false when there was nothing left to revoke.
 */
export function revoke(handle) {
  const state = grants.get(handle);
  if (state?.status === "granted") {
    grants.delete(handle);
    grantedStreams.delete(state.readable);
  } else if (state?.status === "active") state.stop("denied");
  else return false;
  state.status = "revoked";
  return true;
}

/** Returns the grants in tag order, or null without changing any of them. */
function checkHandles(handles) {
  if (!Array.isArray(handles) || handles.length !== TAGS.length) return null;
  const states = handles.map((handle) => grants.get(handle));
  const ordered = TAGS.map((tag) => states.find((state) => state?.tag === tag));
  const usable = ordered.every(
    (state) => state?.status === "granted" && isPausedBinary(state.readable),
  );
  return usable ? ordered : null;
}

function call(api, name, ...args) {
  const values = args.map((arg) => (typeof arg === "number" ? BigInt(arg) : arg));
  return Number(api.functions[`dashboard.${name}`](...values));
}

const initialProgress = () => ({ mask: 7, score: 0, count: 0, stop: 0 });

/** Runs the checked processing shared by live runs and replay. */
function advance(api, progress, tag, byte, limit) {
  const value = byte ?? -1;
  const mask = call(api, "accept", progress.mask, tag, value);
  const score = call(api, "score", progress.score, tag, value);
  requireThat(mask >= 0 && score >= 0, "event refused");
  const count = progress.count + 1;
  return { mask, score, count, stop: call(api, "stop", mask, tag, value, count, limit) };
}

/** Watches one stream and holds at most one undelivered event from it. */
function openSource({ readable, close }, wake, stop) {
  let slot;
  let ended = readable.readableEnded;
  const onEnd = () => {
    ended = true;
    wake();
  };
  const onError = () => stop("error");
  const onClose = () => {
    if (!ended) stop("error");
  };
  let eofTaken = false;
  if (!ended && (readable.destroyed || readable.errored)) stop("error");
  readable.on("error", onError);
  readable.on("close", onClose);
  readable.on("end", onEnd);
  readable.on("readable", wake);

  return {
    fill() {
      if (slot !== undefined || eofTaken) return;
      if (!ended) {
        const chunk = readable.read(1);
        if (chunk !== null) slot = chunk[0];
      } else {
        slot = null;
      }
    },
    isReady: () => slot !== undefined,
    take() {
      const byte = slot;
      slot = undefined;
      if (byte === null) eofTaken = true;
      return byte;
    },
    async release() {
      readable.off("readable", wake);
      readable.off("end", onEnd);
      readable.off("close", onClose);
      // onError stays until the stream settles. A late error must not be fatal.
      try {
        const closing = (async () => close())();
        readable.destroy();
        await closing;
      } finally {
        // Keep the error handler through asynchronous destruction.
        if (!readable.closed) {
          await new Promise((resolve) => readable.once("close", resolve));
        }
        await turn();
        readable.off("error", onError);
      }
    },
  };
}

/**
 * Runs one dashboard over exactly three grants, one per tag, in any order.
 * A refused set resolves as "denied" and keeps its resources with the caller.
 * An accepted set is used up, and every resource in it is released before this
 * resolves. Invalid options reject with TypeError before any grant is used.
 */
export async function select(api, handles, { signal, timeoutMs, maxEvents, onEvent } = {}) {
  requireThat(typeof api?.functions === "object", "an instantiated API is required");
  requireThat(signal === undefined || signal instanceof AbortSignal, "invalid signal");
  requireThat(
    Number.isInteger(timeoutMs) && timeoutMs >= 1 && timeoutMs <= MAX_TIMER_MS,
    "invalid timeoutMs",
  );
  requireThat(
    Number.isInteger(maxEvents) && maxEvents >= 1 && maxEvents <= MAX_EVENTS,
    "invalid maxEvents",
  );
  requireThat(onEvent === undefined || typeof onEvent === "function", "invalid onEvent");
  const requested = Array.isArray(handles) && handles.length === TAGS.length
    ? [handles[0], handles[1], handles[2]] : null;
  const states = checkHandles(requested);
  if (states === null) return { reason: "denied", events: [], score: 0 };

  const events = [];
  let progress = initialProgress();
  let reason = null;
  let pending = false;
  let resume = null;
  const wake = () => {
    pending = true;
    resume?.();
  };
  // The first reason wins.
  const stop = (next) => {
    reason ??= next;
    wake();
  };
  for (const state of states) Object.assign(state, { status: "active", stop });
  const onAbort = () => stop("cancelled");
  const timer = setTimeout(() => stop("timeout"), timeoutMs);
  signal?.addEventListener("abort", onAbort, { once: true });
  if (signal?.aborted) onAbort();
  const sources = states.map((state) => openSource(state, wake, stop));
  const fill = () => sources.forEach((source) => source.fill());

  try {
    let cursor = 0;
    while (reason === null) {
      pending = false;
      fill();
      // One event loop turn per event lets idle peers, timers and aborts in
      // even while a hot producer always has another byte.
      await turn();
      if (reason !== null) break;
      fill();
      if (reason !== null) break;
      const ready = Uint8Array.from(sources, (source) => Number(source.isReady()));
      const tag = call(api, "select", ready, cursor);
      if (tag === -1) {
        if (!pending) await new Promise((resolve) => { resume = resolve; });
        resume = null;
        continue;
      }
      requireThat(ready[tag] === 1, "selection refused");
      const byte = sources[tag].take();
      progress = advance(api, progress, tag, byte, maxEvents);
      cursor = call(api, "cursor", tag);
      const event = Object.freeze({ tag: TAGS[tag], byte });
      events.push(event);
      try {
        const result = onEvent?.(event);
        if (typeof result?.then === "function") {
          Promise.resolve(result).catch(() => {});
          stop("handler");
        }
      } catch {
        stop("handler");
      }
      if (progress.stop !== 0) stop(STOPS[progress.stop]);
    }
  } catch {
    stop("error");
  } finally {
    clearTimeout(timer);
    signal?.removeEventListener("abort", onAbort);
  }

  const final = reason;
  // Stale handles remain spent but cannot retain the whole selector,
  // its listeners, captured data or a closed stream.
  for (const handle of requested) grants.delete(handle);
  for (const state of states) {
    state.stop = null;
    state.status = "used";
  }
  const released = await Promise.allSettled(sources.map((source) => source.release()));
  // A failed release turns a normal stop into an error, but never hides an
  // earlier failure.
  const clean = released.every((item) => item.status === "fulfilled");
  const normal = STOPS.includes(final);
  return { reason: clean || !normal ? final : "error", events, score: progress.score };
}

/**
 * Scores a captured event order with the same checked functions as a live run.
 * Throws TypeError for an order no run could have delivered: a malformed
 * event, one after its source's EOF, or one after the run must have stopped.
 */
export function replay(api, events) {
  requireThat(Array.isArray(events) && events.length <= MAX_EVENTS, "invalid capture");
  let progress = initialProgress();
  for (const event of events) {
    const tag = TAGS.indexOf(event?.tag);
    const byte = event?.byte;
    requireThat(
      tag !== -1 && (byte === null || (Number.isInteger(byte) && byte >= 0 && byte <= 255)),
      "invalid event",
    );
    requireThat(progress.stop === 0, "event after stop");
    progress = advance(api, progress, tag, byte, MAX_EVENTS);
  }
  return progress.score;
}
