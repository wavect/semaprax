// node word-operations.mjs /absolute/generated/site
import assert from "node:assert/strict";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

assert.equal(process.argv.length, 3, "pass the generated site directory");
const { words } = await import(pathToFileURL(join(resolve(process.argv[2]), "schema.js")));
const modulus = 2n ** 64n, sign = 2n ** 63n;
const unsigned = n => ((n % modulus) + modulus) % modulus;
const signed = n => { const value = unsigned(n); return value >= sign ? value - modulus : value; };
const floorDiv = (a, b) => a < 0n && a % b !== 0n ? a / b - 1n : a / b;

// Construct each result from individual binary digits, without JS bitwise operators.
function bits(a, b, operation) {
  let x = unsigned(a), y = unsigned(b), factor = 1n, result = 0n;
  for (let i = 0; i < 64; i++) {
    const left = x % 2n, right = y % 2n;
    if (operation(left, right)) result += factor;
    x /= 2n; y /= 2n; factor *= 2n;
  }
  return signed(result);
}

const values = [-sign, -sign + 1n, -4294967297n, -7n, -1n, 0n, 1n, 7n, 4294967295n, sign - 1n];
let checks = 0;
for (const name of ["i64_bit_and", "i64_bit_or", "i64_bit_xor", "i64_bit_not",
  "i64_shl", "i64_shr", "i64_ushr", "i64_abs", "i64_min", "i64_max"]) {
  assert.equal(typeof words[name], "function", name);
}
for (const a of values) {
  assert.equal(words.i64_bit_not(a), signed(-1n - a)); checks++;
  if (a === -sign) {
    assert.throws(() => words.i64_abs(a), error => error?.code === "overflow");
  } else {
    assert.equal(words.i64_abs(a), a < 0n ? -a : a);
  }
  checks++;
  for (const b of values) {
    assert.equal(words.i64_bit_and(a, b), bits(a, b, (x, y) => x === 1n && y === 1n));
    assert.equal(words.i64_bit_or(a, b), bits(a, b, (x, y) => x === 1n || y === 1n));
    assert.equal(words.i64_bit_xor(a, b), bits(a, b, (x, y) => x !== y));
    assert.equal(words.i64_min(a, b), a < b ? a : b);
    assert.equal(words.i64_max(a, b), a > b ? a : b);
    checks += 5;
  }
  for (let count = 0n; count < 64n; count++) {
    const factor = 2n ** count;
    assert.equal(words.i64_shl(a, count), signed(unsigned(a) * factor));
    assert.equal(words.i64_shr(a, count), floorDiv(a, factor));
    assert.equal(words.i64_ushr(a, count), signed(unsigned(a) / factor));
    checks += 3;
  }
  for (const count of [-sign, -1n, 64n, 65n, sign - 1n]) {
    for (const name of ["i64_shl", "i64_shr", "i64_ushr"]) {
      assert.throws(() => words[name](a, count), error => error?.code === "conversion");
      checks++;
    }
  }
}
console.log(JSON.stringify({ status: "ok", checks }));
