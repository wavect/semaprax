const MAX_ENDPOINT = 16;
const MAX_CAPACITY = 16;
const MAX_SEQUENCE = 1024;
const MAX_REQUESTS = 4096;

// Indexed by the code that the checked `mailbox.admit` returns.
const ADMISSION = ["accepted", "denied", "invalid", "duplicate", "gap", "limit", "full"];

const within = (value, low, high) => Number.isSafeInteger(value) && value >= low && value <= high;

/** True for a plain object with exactly these own keys. Reads no value. */
function hasShape(data, keys) {
  if (data === null || typeof data !== "object") return false;
  const prototype = Object.getPrototypeOf(data);
  if (prototype !== Object.prototype && prototype !== null) return false;
  return Reflect.ownKeys(data).length === keys.length && keys.every(key => Object.hasOwn(data, key));
}

/**
 * Routes messages between ports that a trusted controller attached. The port
 * determines the sender and its grant; an envelope cannot name either.
 * At all times accepted = delivered + discarded + queued.
 */
export class Mailbox {
  #runtime;
  #endpoints = new Map(); // Closed endpoints stay, so an id is never reused.
  #signedOut = false;
  #accepted = 0;
  #delivered = 0;
  #discarded = 0; // Cancellation, shutdown and sign-out.
  #queued = 0;
  #peak = 0;

  constructor(runtime) {
    for (const id of ["mailbox.admit", "mailbox.receive"]) {
      if (typeof runtime?.functions?.[id] !== "function") throw new TypeError(`runtime lacks ${id}`);
    }
    this.#runtime = runtime;
  }

  /** `destination` is the only recipient this port may send to, or 0 for none. */
  attach(port, id, destination, capacity) {
    if (this.#signedOut) throw new Error("mailbox is signed out");
    if (!within(id, 1, MAX_ENDPOINT)) throw new RangeError("invalid endpoint id");
    if (!within(destination, 0, MAX_ENDPOINT)) throw new RangeError("invalid destination");
    if (!within(capacity, 1, MAX_CAPACITY)) throw new RangeError("invalid capacity");
    if (this.#endpoints.has(id)) throw new Error("endpoint id was already used");
    for (const other of this.#endpoints.values()) {
      if (other.port === port) throw new Error("port was already attached");
    }
    const endpoint = {
      port, id, destination, capacity,
      open: true, inbox: [], expected: 1, received: 0, requests: 0,
    };
    port.addEventListener("message", event => this.#serve(endpoint, event.data));
    port.addEventListener("messageerror", () => this.#serve(endpoint, null));
    port.addEventListener("close", () => this.shutdown(id));
    this.#endpoints.set(id, endpoint);
    port.start();
  }

  /** Revokes the port and discards queued messages to and from it. */
  shutdown(id) {
    const endpoint = this.#endpoints.get(id);
    if (!endpoint?.open) return;
    endpoint.open = false;
    for (const other of this.#endpoints.values()) {
      const kept = other === endpoint ? [] : other.inbox.filter(message => message.from !== id);
      this.#discard(other.inbox.length - kept.length);
      other.inbox = kept;
    }
    endpoint.port.close();
  }

  signOut() {
    this.#signedOut = true;
    for (const id of this.#endpoints.keys()) this.shutdown(id);
  }

  stats() {
    let endpoints = 0;
    for (const endpoint of this.#endpoints.values()) endpoints += endpoint.open ? 1 : 0;
    return {
      accepted: this.#accepted,
      delivered: this.#delivered,
      discarded: this.#discarded,
      queued: this.#queued,
      peak: this.#peak,
      endpoints,
    };
  }

  #discard(count) {
    this.#discarded += count;
    this.#queued -= count;
  }

  /** Answers every request on an open port once. The request past the limit closes it. */
  #serve(endpoint, data) {
    if (!endpoint.open) return;
    endpoint.requests += 1;
    const exhausted = endpoint.requests > MAX_REQUESTS;
    let response;
    try {
      response = exhausted ? { status: "limit" } : this.#handle(endpoint, data);
    } catch {
      response = { status: "failed" };
    }
    try {
      endpoint.port.postMessage(response);
    } catch {
      this.shutdown(endpoint.id);
    }
    if (exhausted) this.shutdown(endpoint.id);
  }

  #handle(endpoint, data) {
    if (hasShape(data, ["op", "to", "seq", "value"]) && data.op === "send") {
      return { status: this.#send(endpoint, data) };
    }
    if (hasShape(data, ["op"]) && data.op === "receive") return this.#receive(endpoint);
    if (hasShape(data, ["op", "seq"]) && data.op === "cancel") {
      return { status: this.#cancel(endpoint, data.seq) };
    }
    return { status: "invalid" };
  }

  /** Runs a checked function. A failed or malformed result becomes an exception. */
  #call(name, ...values) {
    const result = this.#runtime.functions[name](...values.map(BigInt));
    if (result?.ok !== true || typeof result.value !== "bigint") throw new Error(`${name} failed`);
    return result.value;
  }

  #send(sender, envelope) {
    const { to } = envelope;
    if (!Number.isSafeInteger(to)) return "invalid";
    const recipient = this.#endpoints.get(to);
    // Authority is settled before the sequence or the value is read.
    if (to !== sender.destination || !recipient?.open) return "denied";
    const { seq, value } = envelope;
    if (!Number.isSafeInteger(seq) || !Number.isSafeInteger(value)) return "invalid";

    const code = this.#call(
      "mailbox.admit", sender.destination, to, sender.expected, seq, value,
      recipient.inbox.length, recipient.capacity, recipient.received,
    );
    const status = ADMISSION[Number(code)] ?? "failed";
    if (status !== "accepted") return status;

    recipient.inbox.push({ from: sender.id, seq, value });
    recipient.received += 1;
    sender.expected += 1;
    this.#accepted += 1;
    this.#queued += 1;
    this.#peak = Math.max(this.#peak, this.#queued);
    return status;
  }

  /** A message that fails its check stays queued. */
  #receive(endpoint) {
    if (endpoint.inbox.length === 0) return { status: "empty" };
    const { from, seq, value } = endpoint.inbox[0];
    if (this.#call("mailbox.receive", from, seq, value) !== BigInt(value)) return { status: "failed" };
    endpoint.inbox.shift();
    this.#delivered += 1;
    this.#queued -= 1;
    return { status: "delivered", from, seq, value };
  }

  /** Withdraws the caller's own undelivered message. Its sequence stays consumed. */
  #cancel(sender, seq) {
    if (!within(seq, 1, MAX_SEQUENCE)) return "invalid";
    const inbox = this.#endpoints.get(sender.destination)?.inbox ?? [];
    const index = inbox.findIndex(message => message.from === sender.id && message.seq === seq);
    if (index < 0) return "missing";
    inbox.splice(index, 1);
    this.#discard(1);
    return "cancelled";
  }
}
