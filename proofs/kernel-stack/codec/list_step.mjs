// Exercise the singleton worker's entire cons fragment in isolation. Keep
// its exact instructions, local indices and branch depths. This synthetic
// harness is neither a certified module nor a source-to-Wasm proof.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const raw = readFileSync(process.argv[2]);
assert.equal(raw.length, 850);
function locate(hex) {
  const pattern = Buffer.from(hex, "hex");
  const index = raw.indexOf(pattern);
  assert.notEqual(index, -1);
  assert.equal(raw.lastIndexOf(pattern), index);
  return index;
}
const from = locate("422a210741002108") + 8; // head and Nil initialization
const stop = locate("23032106230341106a2403") + 11; // publish and advance
const cons = raw.subarray(from, stop);
assert.equal(cons.length, 113);

// All section and body lengths in this tiny wrapper fit a one-byte ULEB.
function vector(items) {
  assert.ok(items.length < 128);
  return [items.length, ...items];
}
const i32 = 0x7f;
const i64 = 0x7e;
const params = [...Array(7).fill(i32), i64, i32];
const body = [
  0, 0x02, 0x40, ...cons, 0x0b, // worker block, including the br 1 target
  0x20, 3, 0x20, 6, 0x0b, // status and result pointer
];
const harness = new WebAssembly.Module(Uint8Array.from([
  0, 97, 115, 109, 1, 0, 0, 0,
  1, ...vector([1, 96, ...vector(params), 2, i32, i32]),
  2, ...vector([1, 1, 101, 1, 109, 2, 0, 1]), // import e.m, minimum one page
  3, ...vector([1, 0]),
  6, ...vector([4, ...Array(4).fill([i32, 1, 0x41, 0, 0x0b]).flat()]),
  7, ...vector([2, 1, 102, 0, 0, 1, 112, 3, 3]), // function f and cursor p
  10, ...vector([1, ...vector(body)]),
]));

const page = 65536;
function arena(initial, maximum, start) {
  const m = new WebAssembly.Memory({ initial, maximum });
  const { f, p } = new WebAssembly.Instance(harness, { e: { m } }).exports;
  p.value = start;
  // Address zero is readable. Its stale length must never become Nil's count.
  new DataView(m.buffer).setUint32(8, 8192, true);
  return { m, p, prepend: (x, q) => f(0, 0, 0, 0, 0, 0, 0, x, q) };
}

function fill(start, count, status) {
  const { m, p, prepend } = arena(start === page ? 1 : 2, 3, start);
  let tail = 0;
  const word = i => i % 2 ? -(1n << 63n) + BigInt(i) : (1n << 63n) - 1n - BigInt(i);
  for (let i = 0; i < count; i++) {
    const addr = start + i * 16;
    assert.deepEqual(prepend(word(i), tail), [0, addr]);
    assert.equal(p.value, addr + 16);
    assert.equal(m.buffer.byteLength, Math.ceil(p.value / page) * page);
    tail = addr;
  }
  // Inspect *every* prior root after growth, including the signed head bits.
  const view = new DataView(m.buffer);
  for (let i = count - 1; i >= 0; i--) {
    assert.equal(tail, start + i * 16);
    assert.equal(view.getBigInt64(tail, true), word(i));
    assert.equal(view.getUint32(tail + 8, true), i + 1);
    tail = view.getUint32(tail + 12, true);
  }
  assert.equal(tail, 0);
  assert.equal(p.value, 3 * page);
  const snapshot = new Uint8Array(m.buffer).slice();
  assert.deepEqual(prepend(99n, p.value - 16), [status, 0]);
  assert.equal(p.value, 3 * page);
  assert.deepEqual(new Uint8Array(m.buffer), snapshot);
}

fill(page, 8192, 19);
fill(page + 16, 8191, 20);
console.log("113-byte cons fragment passed both frontiers and all 16383 cell checks");
