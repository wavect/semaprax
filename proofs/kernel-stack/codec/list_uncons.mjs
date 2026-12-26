// Execute ListExport.uncons in isolation. Only the fragment comes from the
// pinned worker. These synthetic instances are not submitted for certification.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";

const raw = readFileSync(process.argv[2]);
assert.equal(raw.length, 850);
assert.equal(createHash("sha256").update(raw).digest("hex"),
  "426590e6290cc8cf7effde6b36055545754221be10866c41847f4469cba2e89e");

function locate(bytes, hex) {
  const pattern = Buffer.from(hex, "hex");
  const at = bytes.indexOf(pattern);
  assert.notEqual(at, -1);
  assert.equal(bytes.lastIndexOf(pattern), at);
  return at;
}
const from = locate(raw, "200621092009210b"); // result 6 -> list 9 -> operand 11
const stop = locate(raw, "200241086a28020041024f"); // next tag check
const uncons = raw.subarray(from, stop);
assert.equal(uncons.length, 70);

// Preserve worker local indices and types through local 11. Only 2 (frame
// base) and 6 (list pointer) need inputs. All lengths are one-byte ULEBs.
function vector(items) {
  assert.ok(items.length < 128);
  return [items.length, ...items];
}
function worker(fragment) {
  const i32 = 0x7f, i64 = 0x7e;
  const params = [i32, i32, i32, i32, i64, i64, i32];
  const body = [4, 1, i64, 2, i32, 1, i64, 1, i32, ...fragment, 0x0b];
  const module = new WebAssembly.Module(Uint8Array.from([
    0, 97, 115, 109, 1, 0, 0, 0,
    1, ...vector([1, 96, ...vector(params), 0]),
    2, ...vector([1, 1, 101, 1, 109, 2, 0, 2]), // import e.m, two pages
    3, ...vector([1, 0]),
    7, ...vector([1, 1, 102, 0, 0]), // export f
    10, ...vector([1, ...vector(body)]),
  ]));
  const memory = new WebAssembly.Memory({ initial: 2, maximum: 2 });
  const { f } = new WebAssembly.Instance(module, { e: { m: memory } }).exports;
  const bytes = Buffer.from(memory.buffer);
  bytes.fill(0xa5);
  for (const [ptr, head, length, tail] of cells) {
    bytes.writeBigInt64LE(head, ptr);
    bytes.writeUInt32LE(length, ptr + 8);
    bytes.writeUInt32LE(tail, ptr + 12);
  }
  return { bytes, run: (base, ptr) => f(0, 0, base, 0, 0n, 0n, ptr) };
}

const frame = 65504; // worker local 2 is eight bytes before the result
const shared = 65536, left = shared + 16, right = left + 16;
const cells = [
  [shared, 42n, 1, 0],
  [left, -(1n << 63n), 2, shared],
  [right, (1n << 63n) - 1n, 2, shared],
];

function check(host, ptr, head, tail) {
  const { bytes, run } = host;
  bytes.fill(0xd7, frame, frame + 24);
  const expected = Buffer.from(bytes);
  expected.writeBigUInt64LE(ptr === 0 ? 0n : 1n, frame);
  expected.writeBigInt64LE(head, frame + 8);
  expected.writeBigUInt64LE(BigInt(tail), frame + 16);
  run(frame - 8, ptr);
  // Includes padding, the previous and next frame bytes and every heap cell.
  assert.equal(bytes.compare(expected), 0, "unexpected memory after uncons of " + ptr);
}

const original = worker(uncons);
check(original, 0, 0n, 0);
for (const [ptr, head, , tail] of cells) check(original, ptr, head, tail);
check(original, 0, 0n, 0);

// Change just i32.load's offset: +8 reads the length instead of the tail.
// The tag, signed head, zero padding and every unrelated byte must still match.
const changed = Buffer.from(uncons);
changed[locate(changed, "200b28020c360210") + 4] = 8;
const wrong = worker(changed);
check(wrong, left, cells[1][1], 2);
assert.notEqual(wrong.bytes.readUInt32LE(frame + 16), shared);

// Deliberately violate disjointness in a fresh instance. Clearing the result
// now overwrites the source cell before the worker can load its head.
const overlap = worker(uncons);
overlap.run(left - 8, left);
assert.notEqual(overlap.bytes.readBigInt64LE(left), cells[1][1]);
assert.notEqual(overlap.bytes.readBigInt64LE(left + 8), cells[1][1]);
console.log("70-byte uncons fragment passed Nil and shared roots; wrong offset and overlap detected");
