import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { MessageChannel } from "node:worker_threads";
import { Mailbox } from "./broker.mjs";

const args = process.argv.slice(2);
assert.equal(args.length, 1, "usage: node replay.mjs <web-package>");
const [directory] = args;

const REQUEST_MS = 2_000;
const watchdog = setTimeout(() => {
  console.error("mailbox replay timed out");
  process.exit(1);
}, 30_000);

const bindings = await import(pathToFileURL(resolve(directory, "semaprax.bindings.js")));
const runtime = await bindings.instantiateBytes(await readFile(join(directory, "app.wasm")));

function within(promise, label) {
  let timer;
  const expired = new Promise((_, reject) => {
    timer = setTimeout(() => reject(new Error(`timed out: ${label}`)), REQUEST_MS);
  });
  return Promise.race([promise, expired]).finally(() => clearTimeout(timer));
}

// The worker side of one channel: one request in flight, null once closed.
class Endpoint {
  #port;
  #pending = null;
  #open = true;

  constructor(mailbox, id, destination, capacity) {
    const { port1, port2 } = new MessageChannel();
    this.#port = port1;
    this.closed = new Promise((done) => {
      port1.on("close", () => {
        this.#open = false;
        this.#settle(null);
        done();
      });
    });
    port1.on("message", (message) => {
      assert.ok(this.#pending, "unsolicited broker message");
      this.#settle(message);
    });
    mailbox.attach(port2, id, destination, capacity);
  }

  #settle(message) {
    const pending = this.#pending;
    this.#pending = null;
    pending?.(message);
  }

  ask(request) {
    assert.equal(this.#pending, null, "one request in flight");
    if (!this.#open) return Promise.resolve(null);
    return within(new Promise((done) => {
      this.#pending = done;
      this.#port.postMessage(request);
    }), "response");
  }

  send(to, seq, value) { return this.ask({ op: "send", to, seq, value }); }
  receive() { return this.ask({ op: "receive" }); }
  cancel(seq) { return this.ask({ op: "cancel", seq }); }

  async expectClosed() {
    await within(this.closed, "port close");
    assert.equal(await this.receive(), null);
  }
}

// Exact comparison: a refusal that carries any extra member fails here.
async function expect(response, status) {
  assert.deepEqual(await response, { status });
}

async function expectMessage(response, from, seq, value) {
  assert.deepEqual(await response, { status: "delivered", from, seq, value });
}

function expectStats(mailbox, expected) {
  const stats = mailbox.stats();
  for (const [name, value] of Object.entries(expected)) assert.equal(stats[name], value, name);
}

async function session(run, selected = runtime) {
  const mailbox = new Mailbox(selected);
  try {
    await run(mailbox);
  } finally {
    mailbox.signOut();
  }
}

function call(name, ...values) {
  const result = runtime.functions[name](...values.map(BigInt));
  assert.equal(result.ok, true, name);
  return result.value;
}

// Checked source: every decision, its bounds, and the order of refusals.
for (const [expected, ...values] of [
  [0n, 2, 2, 1, 1, 1, 0, 1, 0],
  [0n, 2, 2, 1024, 1024, 1_000_000, 15, 16, 1023],
  [1n, 0, 2, 1, 1, 1, 0, 1, 0],
  [1n, 0, 0, 1, 1, 1, 0, 1, 0],
  [1n, -1, -1, 1, 1, 1, 0, 1, 0],
  [1n, 2, 3, 1, 0, 0, 1, 1, 1024],
  [2n, 2, 2, 1, 0, 1, 0, 1, 0],
  [2n, 2, 2, 1025, 1025, 1, 0, 1, 0],
  [2n, 2, 2, 1, 1, 0, 0, 1, 0],
  [2n, 2, 2, 1, 1, 1_000_001, 0, 1, 0],
  [3n, 2, 2, 3, 2, 1, 1, 1, 1024],
  [4n, 2, 2, 3, 4, 1, 1, 1, 1024],
  [5n, 2, 2, 1, 1, 1, 1, 1, 1024],
  [6n, 2, 2, 1, 1, 1, 1, 1, 1023],
]) assert.equal(call("mailbox.admit", ...values), expected, `admit ${values}`);

for (const [expected, ...values] of [
  [1n, 1, 1, 1],
  [1_000_000n, 16, 1024, 1_000_000],
  [-1n, 0, 1, 1],
  [-1n, 17, 1, 1],
  [-1n, 1, 0, 1],
  [-1n, 1, 1025, 1],
  [-1n, 1, 1, 0],
  [-1n, 1, 1, 1_000_001],
]) assert.equal(call("mailbox.receive", ...values), expected, `receive ${values}`);

for (const [expected, ...values] of [
  [1n, 1, 1],
  [417n, 42, 7],
  [1_000_000n, 100_000, 10],
  [-1n, 0, 1],
  [-1n, 100_001, 1],
  [-1n, 1, 0],
  [-1n, 1, 11],
]) assert.equal(call("mailbox.compose", ...values), expected, `compose ${values}`);

// Attachment: bounds fail closed and an id is never reused in a session.
await session(async (mailbox) => {
  const refuse = (id, destination, capacity) => {
    const { port1, port2 } = new MessageChannel();
    try {
      assert.throws(() => mailbox.attach(port2, id, destination, capacity), `${id}/${capacity}`);
    } finally {
      port1.close();
    }
  };
  for (const id of [0, -1, 1.5, "1"]) refuse(id, 2, 1);
  for (const capacity of [0, 17, 1.5, "1"]) refuse(1, 2, capacity);
  expectStats(mailbox, { endpoints: 0 });

  const first = new Endpoint(mailbox, 1, 2, 1);
  refuse(1, 2, 1);
  await expect(first.receive(), "empty");
  mailbox.shutdown(1);
  await first.expectClosed();
  refuse(1, 2, 1);
  expectStats(mailbox, { endpoints: 0 });
});

// Authority: refused before the payload is inspected, with nothing echoed.
await session(async (mailbox) => {
  const sender = new Endpoint(mailbox, 1, 2, 1);
  await expect(sender.send(2, 1, 11), "denied"); // granted, not attached
  const recipient = new Endpoint(mailbox, 2, 0, 1);
  const peer = new Endpoint(mailbox, 3, 0, 1);

  await expect(peer.send(2, 1, 777), "denied");
  await expect(peer.send(2, "private", { secret: 777 }), "denied");
  await expect(peer.send(0, 1, 777), "denied");
  await expect(sender.send(3, 1, 777), "denied");
  await expect(sender.send(3, -1, "private"), "denied");
  await expect(recipient.receive(), "empty");
  await expect(peer.receive(), "empty");
  expectStats(mailbox, { accepted: 0, delivered: 0, queued: 0, peak: 0, endpoints: 3 });

  // Refusals consumed no sequence; another endpoint cannot see or cancel it.
  await expect(sender.send(2, 1, 11), "accepted");
  await expect(peer.cancel(1), "missing");
  await expect(peer.receive(), "empty");
  await expectMessage(recipient.receive(), 1, 1, 11);
});

// Malformed envelopes change nothing, and a caller cannot name its sender.
await session(async (mailbox) => {
  const sender = new Endpoint(mailbox, 1, 2, 1);
  const recipient = new Endpoint(mailbox, 2, 0, 2);
  const valid = { op: "send", to: 2, seq: 1, value: 5 };
  for (const request of [
    null, undefined, 1, "receive", [], {}, new Map([["op", "receive"]]),
    { op: "unknown" }, { op: 1 }, { op: "receive", extra: 1 },
    { op: "cancel" }, { op: "cancel", seq: "1" }, { op: "cancel", seq: 1, extra: 1 },
    { ...valid, from: 3 }, { op: "send", to: 2, seq: 1 }, { op: "send", to: 2, value: 5 },
    { ...valid, seq: 0 }, { ...valid, seq: 1.5 }, { ...valid, seq: 1n }, { ...valid, seq: 1025 },
    { ...valid, value: 0 }, { ...valid, value: 1_000_001 }, { ...valid, value: "5" },
    { ...valid, value: 5n }, { ...valid, value: NaN }, { ...valid, value: Infinity },
    { ...valid, value: 2 ** 53 }, { ...valid, value: { secret: 5 } },
  ]) await expect(sender.ask(request), "invalid");
  await expect(recipient.receive(), "empty");
  expectStats(mailbox, { accepted: 0, queued: 0, peak: 0 });
  await expect(sender.ask(valid), "accepted");
  await expectMessage(recipient.receive(), 1, 1, 5);
});

// Ordering, backpressure and cancellation, replayed for an equal transcript.
async function ordering() {
  const transcript = [];
  await session(async (mailbox) => {
    const a = new Endpoint(mailbox, 1, 3, 1);
    const b = new Endpoint(mailbox, 2, 3, 1);
    const inbox = new Endpoint(mailbox, 3, 0, 3);
    const step = async (response, status) => {
      const actual = await response;
      assert.deepEqual(actual, { status });
      transcript.push(actual);
    };
    const take = async (from, seq, value) => {
      const actual = await inbox.receive();
      assert.deepEqual(actual, { status: "delivered", from, seq, value });
      transcript.push(actual);
    };

    await step(a.send(3, 2, 102), "gap");
    await step(a.send(3, 1, 101), "accepted");
    await step(a.send(3, 1, 101), "duplicate");
    await step(b.send(3, 1, 201), "accepted");
    await step(a.send(3, 2, 102), "accepted");
    await step(b.send(3, 2, 202), "full");
    await step(b.send(3, 1, 202), "duplicate");
    await step(b.send(3, 3, 203), "gap");
    await take(1, 1, 101);
    await step(b.send(3, 2, 202), "accepted"); // full consumed no sequence
    await step(a.cancel(1), "missing"); // already delivered
    await step(inbox.cancel(2), "missing"); // not its own message
    await step(a.cancel(2), "cancelled");
    await step(a.cancel(2), "missing");
    await step(a.send(3, 2, 102), "duplicate"); // cancellation consumed it
    await step(a.send(3, 3, 103), "accepted"); // and released the slot
    await take(2, 1, 201);
    await take(2, 2, 202);
    await take(1, 3, 103);
    await step(inbox.receive(), "empty");
    expectStats(mailbox, { accepted: 5, delivered: 4, queued: 0, peak: 3, endpoints: 3 });
  });
  return transcript;
}
assert.deepEqual(await ordering(), await ordering());

// The accepted budget belongs to the recipient, across all of its senders.
await session(async (mailbox) => {
  const a = new Endpoint(mailbox, 1, 3, 1);
  const b = new Endpoint(mailbox, 2, 3, 1);
  const inbox = new Endpoint(mailbox, 3, 0, 1);
  for (let index = 0; index < 1024; index += 1) {
    const [sender, from] = index % 2 === 0 ? [a, 1] : [b, 2];
    const seq = Math.floor(index / 2) + 1;
    await expect(sender.send(3, seq, index + 1), "accepted");
    await expectMessage(inbox.receive(), from, seq, index + 1);
  }
  await expect(a.send(3, 513, 1), "limit");
  await expect(b.send(3, 513, 1), "limit");
  await expect(inbox.receive(), "empty");
  expectStats(mailbox, { accepted: 1024, delivered: 1024, discarded: 0, queued: 0, peak: 1 });
});

// A port answers 4096 requests, then closes; at most one final "limit".
await session(async (mailbox) => {
  const busy = new Endpoint(mailbox, 1, 0, 1);
  const sender = new Endpoint(mailbox, 2, 1, 1);
  for (let index = 0; index < 4096; index += 1) await expect(busy.receive(), "empty");
  const last = await busy.receive();
  if (last !== null) assert.deepEqual(last, { status: "limit" });
  await busy.expectClosed();
  await expect(sender.send(1, 1, 1), "denied");
});

// Shutdown discards queued messages both from and to the endpoint.
await session(async (mailbox) => {
  const a = new Endpoint(mailbox, 1, 2, 2);
  const b = new Endpoint(mailbox, 2, 1, 2);
  const c = new Endpoint(mailbox, 3, 2, 1);
  await expect(a.send(2, 1, 11), "accepted");
  await expect(c.send(2, 1, 31), "accepted");
  await expect(b.send(1, 1, 21), "accepted");
  expectStats(mailbox, { queued: 3, peak: 3, endpoints: 3 });
  mailbox.shutdown(1);
  await a.expectClosed();
  assert.deepEqual(mailbox.stats(), {
    accepted: 3, delivered: 0, discarded: 2, queued: 1, peak: 3, endpoints: 2,
  });
  await expect(b.send(1, 2, 22), "denied");
  await expectMessage(b.receive(), 3, 1, 31); // the unrelated sender survives
  await expect(b.receive(), "empty");
});

// Sign-out closes every port and leaves nothing queued.
await session(async (mailbox) => {
  const a = new Endpoint(mailbox, 1, 2, 2);
  const b = new Endpoint(mailbox, 2, 1, 2);
  await expect(a.send(2, 1, 11), "accepted");
  await expect(a.send(2, 2, 12), "accepted");
  await expect(b.send(1, 1, 21), "accepted");
  mailbox.signOut();
  await a.expectClosed();
  await b.expectClosed();
  assert.deepEqual(mailbox.stats(), {
    accepted: 3, delivered: 0, discarded: 3, queued: 0, peak: 3, endpoints: 0,
  });
});

// A failing checked call refuses without exposing its reason or the payload.
const substitute = (name, body) => ({ functions: { ...runtime.functions, [name]: body } });
for (const body of [
  () => { throw new Error("private"); },
  () => ({ ok: false, status: { domain_id: "private", code: 1 } }),
  () => ({ ok: true, value: 99n }),
]) {
  await session(async (mailbox) => {
    const sender = new Endpoint(mailbox, 1, 2, 1);
    const recipient = new Endpoint(mailbox, 2, 0, 1);
    await expect(sender.send(2, 1, 777), "failed");
    await expect(recipient.receive(), "empty");
    expectStats(mailbox, { accepted: 0, queued: 0 });
  }, substitute("mailbox.admit", body));
}
for (const body of [
  () => { throw new Error("private"); },
  () => ({ ok: false, status: { domain_id: "private", code: 1 } }),
  () => ({ ok: true, value: -1n }),
]) {
  await session(async (mailbox) => {
    const sender = new Endpoint(mailbox, 1, 2, 1);
    const recipient = new Endpoint(mailbox, 2, 0, 1);
    await expect(sender.send(2, 1, 777), "accepted");
    await expect(recipient.receive(), "failed");
    expectStats(mailbox, { delivered: 0 });
  }, substitute("mailbox.receive", body));
}

clearTimeout(watchdog);
console.log("mailbox replay passed");
