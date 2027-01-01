// Observe each Bytes allocation and drop of one flat_helper.spx run (#3986).
//
// Run from a directory holding the generated site/semaprax.js and
// site/app.wasm. Both are used unchanged. Only the import object is wrapped,
// for a single WebAssembly.instantiate call in this process. Every wrapped
// import still performs the generated host operation.
//
// Stdout is a JSON array: the first payload byte of each drop, in run order.
// Any mismatch throws, so the process exits nonzero without that output.
//
// Usage: observe.mjs [--overflow] [--sized [--local]]
// --overflow expects the callee to fail after the first transfer.
// --sized expects the fixture variant whose leaves are uniquely sized copies.
// --local also expects one owned local, allocated after each envelope (#4162).
//
// Limits: this sees host calls made by Wasm in Node. It does not observe the
// interpreter or native targets, other failure paths or other programs.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

const flags = process.argv.slice(2);
const overflow = flags[0] === "--overflow";
if (overflow) flags.shift();
const sized = flags[0] === "--sized";
if (sized) flags.shift();
const local = sized && flags[0] === "--local";
if (local) flags.shift();
require(flags.length === 0, `unexpected arguments ${JSON.stringify(flags)}`);

// make() allocates left, right, trailing. Cleanup runs in reverse order, after
// any leaf that settle() has already transferred to consume(). With --local the
// caller of make() then allocates 9s, which drop before its remaining leaves.
const SIZES = [[7, 4017], [5, 4329], [1, 4665], ...(local ? [[9, 4791]] : [])];
const ALLOCATED = sized
  ? SIZES.map(([byte, length]) => Array(length).fill(byte))
  : [[7], [5, 6], [1, 2, 3]];
const LONGEST = Math.max(...ALLOCATED.map(payload => payload.length));
const CALLS = local ? [
  ["early return", [7, 9, 1, 5]],
  ["normal return", [7, 5, 9, 1]],
  ["discard", [9, 1, 5, 7]],
] : [
  ["early return", [7, 1, 5]],
  ["normal return", [7, 5, 1]],
  ["discard", [1, 5, 7]],
];
// Any other import could allocate or release an owner unseen, so calling one
// is an error. Importing one without calling it is harmless. byte_range needs
// no import: the module builds the range descriptor that spx_bytes_copy reads.
const OBSERVABLE = new Set([
  "spx_add", "spx_sub", "spx_mul", "spx_div", "spx_rem", "spx_neg",
  "spx_contract_fail", "spx_bytes_copy", "spx_bytes_get", "spx_bytes_drop",
  "spx_bytes_as_slice",
]);

function require(condition, message) {
  if (!condition) throw new Error(`ownership observation: ${message}`);
}

// Error text only. A sized payload is shown as [byte, count] runs, which keeps
// every difference visible without printing thousands of bytes.
function describe({ kind, payload }) {
  if (!sized) return JSON.stringify({ kind, payload });
  const runs = [];
  for (const byte of payload) {
    const last = runs.at(-1);
    if (last?.[0] === byte) last[1] += 1;
    else runs.push([byte, 1]);
  }
  return JSON.stringify({ kind, runs });
}

const events = [];
const payloads = new Map();
const live = new Set();

function instrument(env) {
  const { spx_bytes_copy: copy, spx_bytes_drop: drop, spx_bytes_get: get } = env;
  for (const operation of [copy, drop, get]) {
    require(typeof operation === "function", "byte import is absent");
  }
  const read = carrier => {
    const bytes = [];
    for (let byte; (byte = get(carrier, BigInt(bytes.length))) >= 0;) { require(bytes.length < LONGEST, "unexpected payload size"); bytes.push(byte); }
    return bytes;
  };
  const wrapped = {};
  for (const [name, operation] of Object.entries(env)) {
    wrapped[name] = OBSERVABLE.has(name) ? operation : () => {
      throw new Error(`ownership observation: unexpected call to ${name}`);
    };
  }
  wrapped.spx_bytes_copy = source => {
    const carrier = copy(source);
    require(carrier !== 0n, "allocation failed");
    require(!payloads.has(carrier), `carrier ${carrier} was issued twice`);
    const payload = read(carrier);
    payloads.set(carrier, payload);
    live.add(carrier);
    events.push({ kind: "allocate", payload });
    return carrier;
  };
  wrapped.spx_bytes_drop = carrier => {
    require(payloads.has(carrier), `drop of unknown carrier ${carrier}`);
    require(live.has(carrier), `second drop of carrier ${carrier}`);
    const payload = read(carrier);
    require(
      JSON.stringify(payload) === JSON.stringify(payloads.get(carrier)),
      `payload of carrier ${carrier} changed before its drop`,
    );
    drop(carrier);
    let released = false;
    try {
      get(carrier, 0n);
    } catch {
      released = true;
    }
    require(released, `carrier ${carrier} is readable after its drop`);
    live.delete(carrier);
    events.push({ kind: "drop", payload });
  };
  return wrapped;
}

const { instantiateBytes, semanticStatus } = await import(pathToFileURL(resolve("site/semaprax.js")).href);
const bytes = readFileSync("site/app.wasm");
const original = WebAssembly.instantiate;
let instantiations = 0;
let result;
WebAssembly.instantiate = (source, imports) => {
  instantiations += 1;
  return original.call(WebAssembly, source, { ...imports, env: instrument(imports.env) });
};
try {
  result = await instantiateBytes(bytes);
} finally {
  WebAssembly.instantiate = original;
}
require(instantiations === 1, `expected one instantiation, got ${instantiations}`);
require(events.length === 0, "owners changed before the invocation");

if (overflow) {
  let failure;
  try { result.instance.exports.semaprax_main(); } catch (error) { failure = semanticStatus(error); }
  require(failure?.domain_id === "semaprax.arithmetic.v1" && failure.code === 1,
    `expected addition overflow, got ${JSON.stringify(failure)}`);
} else {
  const value = result.instance.exports.semaprax_main();
  require(value === 82n, `unexpected value ${value}`);
}
require(live.size === 0, `${live.size} owners were never dropped`);

// Each call must settle every owner it allocated before the next one allocates.
const expected = (overflow ? CALLS.slice(0, 1) : CALLS).flatMap(([call, order]) => [
  ...ALLOCATED.map(payload => ({ call, kind: "allocate", payload })),
  ...order.map(first => ({
    call, kind: "drop", payload: ALLOCATED.find(payload => payload[0] === first),
  })),
]);
require(
  events.length === expected.length,
  `expected ${expected.length} events, got [${events.map(describe).join(",")}]`,
);
expected.forEach(({ call, kind, payload }, index) => {
  // Every byte and the length take part, in both modes.
  const want = JSON.stringify({ kind, payload });
  const got = JSON.stringify(events[index]);
  require(got === want,
    `${call}, event ${index}: expected ${describe({ kind, payload })}, got ${describe(events[index])}`);
});

const drops = events.filter(event => event.kind === "drop");
console.log(JSON.stringify(drops.map(event => event.payload[0])));
