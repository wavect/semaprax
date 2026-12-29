// node text-length.mjs /path/to/generated/workboard (Node.js 22+)
import assert from "node:assert/strict";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

const { len, lenChars } = await import(pathToFileURL(resolve(process.argv[2], "runtime.js")));
const encoder = new TextEncoder();
let cases = 0;
function check(text) {
  const label = `case ${++cases}, ${text.length} UTF-16 units`;
  assert.equal(len(text), BigInt(encoder.encode(text).length), "bytes: " + label);
  assert.equal(lenChars(text), BigInt(Array.from(text).length), "characters: " + label);
}

const edges = [
  "", "\0", "A", "\x7f", "\u0080", "\u07ff", "\u0800", "e\u0301", "é", "雪",
  "\ud7ff", "\ue000", "\ufffd", "\uffff", "\u{10000}", "\u{10ffff}",
  "\ud800", "\udbff", "\udc00", "\udfff",
];
for (const a of edges) for (const b of edges) check(a + b);

for (const boundary of [31, 32, 63, 64, 127, 128, 255, 256, 1024, 4096, 16384]) {
  for (const n of [boundary - 1, boundary, boundary + 1]) {
    const prefix = "a".repeat(n - 1);
    // Exact input lengths, including isolated final halves and a final pair.
    for (const tail of ["a", "é", "雪", "\ud800", "\udfff"]) check(prefix + tail);
    check("a".repeat(n - 2) + "😀");
    // Split a pair across the boundary, then interrupt it with an ASCII unit.
    check(prefix + "\ud800" + "\udc00z");
    check(prefix + "\ud800x\udc00z");
  }
}

let seed = 3560;
function next(limit) {
  seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
  return Math.floor(seed * limit / 0x100000000);
}
for (let i = 0; i < 1024; i++) {
  let text = "";
  for (let n = next(64); n > 0; n--) {
    text += next(3) ? edges[next(edges.length)] : String.fromCodePoint(next(0x110000));
  }
  check(text);
}
check("a".repeat(262144));
check("😀".repeat(131072));
check("雪\udfff\ud800xé😀\0".repeat(32768));
console.log(`Workboard byte and character lengths matched ${cases} cases`);
