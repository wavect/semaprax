// node text-order.mjs /path/to/generated/workboard (Node.js 22+)
import assert from "node:assert/strict";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

const { compareStrings } = await import(pathToFileURL(resolve(process.argv[2], "runtime.js")));
const encoder = new TextEncoder();
const cases = [];
function pair(a, b) {
  const order = Buffer.compare(encoder.encode(a), encoder.encode(b));
  cases.push([a, b, order]);
}

const edges = [
  "", "\0", "\0a", "A", "a", "a\0", "a\0b", "aa", "ab", "z",
  "\x7f", "\u0080", "\u07ff", "\u0800", "e\u0301", "é", "雪",
  "\ud7ff", "\ue000", "\ufffd", "\uffff", "\u{10000}", "😀", "\u{10ffff}",
  "\ud800", "\udbff", "\udc00", "\udfff", "\ud800x", "\ufffdx",
  "\ud800\ud800", "\ufffd\ufffd", "\ud800\ud800\udc00", "\ufffd\u{10000}",
];
for (const a of edges) for (const b of edges) pair(a, b);

// Shared prefixes exercise later differences. Adjacent pieces can complete
// a surrogate pair across a boundary or leave either half unpaired.
let seed = 3543;
function next(limit) {
  seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
  return Math.floor(seed * limit / 0x100000000);
}
function fragment() {
  let text = "";
  for (let n = next(9); n > 0; n--) {
    text += next(3) ? edges[next(edges.length)] : String.fromCodePoint(next(0x110000));
  }
  return text;
}
for (let i = 0; i < 1024; i++) {
  const prefix = fragment(), a = prefix + fragment(), b = prefix + fragment();
  pair(a, b);
  pair(b, a);
  pair(prefix, a);
  pair(a, a.toWellFormed());
}

const { encode } = TextEncoder.prototype;
let calls = 0;
try {
  TextEncoder.prototype.encode = function (value) {
    calls++;
    return encode.call(this, value);
  };
  for (const [a, b, expected] of cases) {
    const actual = compareStrings(a, b);
    if (actual !== expected) assert.equal(actual, expected, JSON.stringify([a, b]));
  }
} finally {
  TextEncoder.prototype.encode = encode;
}
assert.equal(calls, 0, "compareStrings must not encode its inputs");
console.log(`Workboard UTF-8 order matched ${cases.length} pairs without TextEncoder.encode calls`);
