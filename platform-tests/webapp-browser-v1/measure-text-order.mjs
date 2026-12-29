// node measure-text-order.mjs WORKBOARD_ROOT (Node.js 22+)
// Time only repeated comparisons on prebuilt strings, including the checksum loop.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

assert.equal(process.argv.length, 3, "pass the generated Workboard directory");
const runtime = pathToFileURL(resolve(process.argv[2], "runtime.js"));
const { compareStrings } = await import(runtime);
const runtimeSha256 = createHash("sha256").update(readFileSync(runtime)).digest("hex");

// src/webapp/runtime/runtime.js at 4f924f4c7, with only the function name changed.
function legacy(a, b) {
  const encoder = new TextEncoder(), left = encoder.encode(a), right = encoder.encode(b);
  const shared = Math.min(left.length, right.length);
  for (let i = 0; i < shared; i++) if (left[i] !== right[i]) return left[i] < right[i] ? -1 : 1;
  return left.length < right.length ? -1 : left.length > right.length ? 1 : 0;
}

const warmupPairs = 2, measuredPairs = 8, poolSize = 32;
const oracle = (a, b) => Buffer.compare(Buffer.from(a), Buffer.from(b));
for (const [a, b] of [["", ""], ["é", "éa"], ["😀a", "😀"], ["\ud800", "\ufffd"], ["\udfff", "😀"]]) {
  for (const compare of [legacy, compareStrings]) assert.equal(compare(a, b), oracle(a, b));
}

function corpus(mixed, bytes, position) {
  // Both differing fragments have the same byte length. The mixed pair
  // deliberately orders a BMP scalar before a supplementary scalar in UTF-8.
  const [low, high] = mixed ? ["\ue000a", "\u{10000}"] : ["a", "z"];
  const unit = mixed ? "Aé中😀" : "abcdefghij";
  const length = bytes - Buffer.byteLength(low) - 2;
  const fill = unit.repeat(Math.floor(length / 10)) + "x".repeat(length % 10);
  return Array.from({ length: poolSize }, (_, i) => {
    const tag = String(i).padStart(2, "0");
    const make = diff => position === "early" ? diff + tag + fill :
      position === "late" ? tag + fill + diff : tag + unit + diff + fill.slice(unit.length);
    const a = make(low), b = make(high);
    assert.equal(Buffer.byteLength(a), bytes);
    assert.equal(Buffer.byteLength(b), bytes);
    return i % 3 === 0 ? [b, a] : [a, b];
  });
}

function run(compare, pairs, iterations) {
  let checksum = 0;
  for (let i = 0; i < iterations; i++) {
    const pair = pairs[i % pairs.length];
    checksum = (Math.imul(checksum, 31) + compare(pair[0], pair[1])) | 0;
  }
  return checksum;
}

function measure(mixed, bytes, position) {
  const pairs = corpus(mixed, bytes, position);
  const iterations = bytes === 32 ? 8192 : 2048;
  const signs = pairs.map(([a, b]) => {
    const expected = oracle(a, b);
    assert.notEqual(expected, 0);
    assert.equal(legacy(a, b), expected);
    assert.equal(compareStrings(a, b), expected);
    return expected;
  });
  let checksum = 0;
  for (let i = 0; i < iterations; i++) checksum = (checksum * 31 + signs[i % poolSize]) | 0;
  const samples = [[], []], implementations = [legacy, compareStrings];
  for (let round = 0; round < warmupPairs + measuredPairs; round++) {
    for (const index of round % 2 ? [1, 0] : [0, 1]) {
      const start = process.hrtime.bigint();
      const actual = run(implementations[index], pairs, iterations);
      const elapsed = process.hrtime.bigint() - start;
      assert.equal(actual, checksum);
      if (round >= warmupPairs) samples[index].push(Number(elapsed) / iterations);
    }
  }
  const [legacyNs, generatedNs] = samples.map(values => {
    const ordered = [...values].sort((a, b) => a - b), mid = ordered.length / 2;
    return (ordered[mid - 1] + ordered[mid]) / 2;
  });
  return { alphabet: mixed ? "mixed" : "ASCII", bytes, position, iterations, checksum,
    medianNsPerOp: { legacy: legacyNs, generated: generatedNs }, legacyOverGenerated: legacyNs / generatedNs,
    samplesNsPerOp: { legacy: samples[0], generated: samples[1] } };
}

const results = [];
for (const mixed of [false, true]) {
  results.push(measure(mixed, 32, "middle"), measure(mixed, 4096, "early"), measure(mixed, 4096, "late"));
}
console.log(JSON.stringify({ node: process.version, platform: process.platform, arch: process.arch,
  baseline: "4f924f4c7", runtimeSha256, warmupPairs, measuredPairs, poolSize, results }, null, 2));
