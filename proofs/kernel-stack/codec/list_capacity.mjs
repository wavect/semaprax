// Run on the exact singleton fixture in test_certificate.ReadOnly. Only
// the first instance runs the certified bytes. The two probes are controls.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const bytes = readFileSync(process.argv[2]);
assert.equal(bytes.length, 850);

function unique(fragment) {
  const pos = bytes.indexOf(fragment);
  assert.notEqual(pos, -1);
  assert.equal(bytes.lastIndexOf(fragment), pos);
  return pos;
}

const failures = [];
const env = { spx_contract_fail: code => failures.push(code) };
for (const name of ["add", "sub", "mul", "div", "rem", "neg"]) {
  env["spx_" + name] = () => assert.fail("unexpected arithmetic import");
}
function entry(raw) {
  return new WebAssembly.Instance(new WebAssembly.Module(raw), { env }).exports.semaprax_main;
}

assert.equal(entry(bytes)(), 42n);
assert.deepEqual(failures, []);

// Change only the memory section, retaining the initial page and capping
// the maximum at one. memory.grow must fail and the import returns to a trap.
const section = Buffer.from([5, 3, 1, 0, 1]);
const at = unique(section);
const capped = Buffer.concat([
  bytes.subarray(0, at), Buffer.from([5, 4, 1, 1, 1, 1]), bytes.subarray(at + section.length),
]);
assert.throws(entry(capped), WebAssembly.RuntimeError);
assert.deepEqual(failures, [20]);

// Run the actual shift and comparison with two local inputs in place of
// global.get 3 and memory.size. This probe has no memory of its own.
const pos = unique(Buffer.from("23034110763f004f", "hex"));
const op = bytes.subarray(pos, pos + 8);
const body = [0, 0x20, 0, ...op.subarray(2, 5), 0x20, 1, op[7], 0x0b];
const probe = new WebAssembly.Module(Uint8Array.from([
  0, 97, 115, 109, 1, 0, 0, 0,
  1, 7, 1, 96, 2, 127, 127, 1, 127, // (i32, i32) -> i32
  3, 2, 1, 0,
  7, 5, 1, 1, 102, 0, 0, // export f
  10, body.length + 2, 1, body.length, ...body,
]));
const grow = new WebAssembly.Instance(probe).exports.f;
for (let pages = 1; pages < 65536; pages++) {
  assert.equal(grow(pages * 65536 - 16, pages), 0);
  assert.equal(grow(pages * 65536, pages), 1);
}
// The prior i32 capacity wrapped to zero. The final cell is reserved.
assert.equal(65536 << 16, 0);
for (const cursor of [65536, 0xffff0010, 0xffffffe0]) {
  assert.equal(grow(cursor, 65536), 0);
}
console.log("singleton 42, capped copy status 20 then trap, 131073 page comparisons passed");
