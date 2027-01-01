// node measure-text-length.mjs WORKBOARD_ROOT (Node.js 22+)
// Timings include the same pool lookup, BigInt result and checksum loop.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

assert.equal(process.argv.length, 3, "pass the generated Workboard directory");
const runtime = pathToFileURL(resolve(process.argv[2], "runtime.js"));
const { len, lenChars } = await import(runtime);
const runtimeSha256 = createHash("sha256").update(readFileSync(runtime)).digest("hex");

// src/webapp/runtime/runtime.js at 659d56658, with only the function names changed.
const enc = new TextEncoder();
const legacyLen = (s) => BigInt(enc.encode(s).length);
const legacyLenChars = (s) => { let n = 0n; for (const _ of s) n++; return n; };

const warmupPairs = 2, measuredPairs = 8;
const byteCount = s => BigInt(Buffer.byteLength(s, "utf8"));
function scalarCount(s) {
  let n = 0;
  for (const _ of s) n++;
  return BigInt(n);
}
const operations = [
  ["len", legacyLen, len, byteCount],
  ["lenChars", legacyLenChars, lenChars, scalarCount],
];
for (const [, legacy, generated, oracle] of operations) {
  for (const s of ["", "a\0b", "e\u0301", "é中😀", "\ud800", "\udfff", "a\ud800\ud800\udc00b"]) {
    assert.equal(legacy(s), oracle(s));
    assert.equal(generated(s), oracle(s));
  }
}

function corpus(mixed, units, size) {
  return Array.from({ length: size }, (_, i) => {
    const tag = String(i).padStart(2, "0");
    const unit = mixed ? (i % 2 ? "Ωह🙂zé" : "Aé中😀") : "abcdef";
    const room = units - tag.length;
    // Keep supplementary pairs intact at the boundary.
    const s = tag + unit.repeat(Math.floor(room / unit.length)) + "x".repeat(room % unit.length);
    assert.equal(s.length, units);
    return s;
  });
}

function run(length, pool, iterations) {
  let checksum = 0;
  for (let i = 0; i < iterations; i++) {
    checksum = (Math.imul(checksum, 31) + Number(length(pool[i % pool.length]))) | 0;
  }
  return checksum;
}

function measure([operation, legacy, generated, oracle], pool, iterations) {
  const expected = pool.map(s => {
    const n = oracle(s);
    assert.equal(legacy(s), n);
    assert.equal(generated(s), n);
    return Number(n);
  });
  let checksum = 0;
  for (let i = 0; i < iterations; i++) checksum = (checksum * 31 + expected[i % pool.length]) | 0;
  const samples = [[], []], implementations = [legacy, generated];
  for (let round = 0; round < warmupPairs + measuredPairs; round++) {
    for (const index of round % 2 ? [1, 0] : [0, 1]) {
      const start = process.hrtime.bigint();
      const actual = run(implementations[index], pool, iterations);
      const elapsed = process.hrtime.bigint() - start;
      assert.equal(actual, checksum);
      if (round >= warmupPairs) samples[index].push(Number(elapsed) / iterations);
    }
  }
  const [legacyNs, generatedNs] = samples.map(values => {
    const ordered = [...values].sort((a, b) => a - b), mid = ordered.length / 2;
    return (ordered[mid - 1] + ordered[mid]) / 2;
  });
  return { operation, utf16Units: pool[0].length, poolSize: pool.length, iterations, checksum,
    medianNsPerOp: { legacy: legacyNs, generated: generatedNs }, legacyOverGenerated: legacyNs / generatedNs,
    samplesNsPerOp: { legacy: samples[0], generated: samples[1] } };
}

const results = [];
for (const mixed of [false, true]) {
  for (const [units, size, iterations] of [[32, 16, 8192], [4096, 16, 128], [256 * 1024, 2, 2]]) {
    const pool = corpus(mixed, units, size);
    for (const operation of operations) {
      results.push({ alphabet: mixed ? "mixed" : "ASCII", ...measure(operation, pool, iterations) });
    }
  }
}
console.log(JSON.stringify({ node: process.version, v8: process.versions.v8, platform: process.platform,
  arch: process.arch, baseline: "659d56658", runtimeSha256, warmupPairs, measuredPairs, results }, null, 2));
