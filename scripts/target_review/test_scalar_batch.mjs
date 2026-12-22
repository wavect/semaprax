import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { appendFileSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { isAbsolute, join } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";

const dir = mkdtempSync(join(tmpdir(), "scalar-batch-"));
after(() => rmSync(dir, { recursive: true, force: true }));
const tool = fileURLToPath(new URL("./scalar_batch.mjs", import.meta.url));
const sha = bytes => "sha256:" + createHash("sha256").update(bytes).digest("hex");
const calc = join(dir, "calculator"), sum = join(dir, "sum");
const wide = join(dir, "wide");
const manifest = "semaprax.scalar-exports.json";
const add = rows => JSON.stringify(["calculator.add", rows]);
const yes = add([["19", "23"]]);

before(() => {
  const spx = process.env.SPX;
  assert.ok(isAbsolute(spx), "Set SPX to a trusted absolute compiler path");
  function build(name, ids, out) {
    const source = isAbsolute(name) ? name : fileURLToPath(new URL("../../" + name, import.meta.url));
    const r = spawnSync(spx, ["build", source, "--target", "web",
      ...ids.flatMap(id => ["--export", id]), "-o", out], { cwd: dir, timeout: 30000 });
    assert.ifError(r.error);
    assert.equal(r.status, 0, r.stderr.toString());
  }
  build("examples/calculator.spx",
    ["calculator.add", "calculator.divide", "calculator.not", "calculator.is-negative"], calc);
  build("proofs/darwin-sum/sum.spx", ["lib.down"], sum);
  const fixture = join(dir, "wide.spx");
  const types = ["bool", "i64", "i32", "char", "u8", "f32", "f64"];
  writeFileSync(fixture, [
    "module batch;",
    ...types.map(t => `@id("id.${t}") fn pick_${t}(x: ${t}) -> ${t} { x }`),
    '@id("id.mixed") fn select(flag: bool, a: i64, b: i32, c: char, d: u8, e: f32, f: f64) -> f64 { if flag { f } else { 2.5 } }',
    '@id("app.main") fn main() -> i64 { 0 }',
  ].join("\n"));
  build(fixture, [...types, "mixed"].map(t => "id." + t), wide);
});
function cli(status, path, input, ...args) {
  const r = spawnSync(process.execPath, [tool, path, ...args], { cwd: dir, input, timeout: 10000 });
  assert.ifError(r.error);
  assert.equal(r.status, status, r.stderr.toString());
  if (status === 2) {
    assert.equal(r.stdout.length, 0);
    return r.stderr.toString().trimEnd();
  }
  assert.equal(r.stderr.length, 0);
  assert.equal(r.stdout.at(-1), 10);
  const doc = JSON.parse(r.stdout);
  assert.equal(doc.schema, "semaprax.scalar-batch.v1");
  assert.equal(doc.request, sha(input));
  assert.equal(doc.package, sha(readFileSync(join(path, manifest))));
  return { bytes: r.stdout, results: doc.results };
}

test("lossless signed endpoints and overflow followed by successful addition", () => {
  const min = "-9223372036854775808", max = "9223372036854775807";
  const request = add([[min, "0"], [max, "0"], [max, "1"], [min, "-1"], ["19", "23"]]);
  const failure = ["semaprax.arithmetic.v1", 1];
  assert.deepEqual(cli(1, calc, request).results, [min, max, failure, failure, "42"]);
});
test("contract and call-depth failures cannot poison the remaining calls", () => {
  const request = JSON.stringify(["lib.down", [["-1"], ["0"], ["256"], ["255"], ["64"]]]);
  assert.deepEqual(cli(1, sum, request).results, [
    ["semaprax.contract.v1", 1], "0", ["semaprax.runtime.v1", 1], "32640", "2080",
  ]);
});
test("booleans are distinct from integral lanes in both directions", () => {
  const request = JSON.stringify(["calculator.not", [[false], [true]]]);
  assert.deepEqual(cli(0, calc, request).results, [true, false]);
  assert.deepEqual(cli(0, calc, '["calculator.is-negative",[["0"],["-1"]]]').results, [false, true]);
  assert.equal(cli(2, calc, '["calculator.not",[["false"]]]'), "argument-invalid");
});
test("the entire request must fit the selected ABI", () => {
  for (const bad of [false, 0, 9007199254740992, "01", "-0", "+1", "1e2", "0.5",
    "9223372036854775808", "-9223372036854775809", null, []]) {
    assert.equal(cli(2, calc, add([["19", "23"], [bad, "0"]])), "argument-invalid");
  }
  assert.equal(cli(2, calc, add([["0"]])), "arity-invalid");
  assert.equal(cli(2, calc, add([["0", "0", "0"]])), "arity-invalid");
  assert.equal(cli(2, calc, '["calculator.multiply",[["0","1"]]]'), "unknown-export");
});
test("strict framing and request ceilings", () => {
  for (const bad of ["", "{}", "[]", " " + yes, yes + "\r\n", yes + yes, yes + "\n\n",
    Buffer.from([255]), add([]), add(Array(257).fill(["1", "2"])), '["../bad",[[]]]']) {
    assert.equal(cli(2, calc, bad), "request-invalid");
  }
  const max = Array(256).fill(["1", "2"]);
  assert.deepEqual(cli(0, calc, add(max) + "\n").results, Array(256).fill("3"));
  assert.equal(cli(2, calc, " ".repeat(65537)), "request-limit");
});
test("exact replay binds the LF, package, status and result bytes", () => {
  const request = '["calculator.divide",[["1","0"],["12","4"]]]';
  const { bytes, results } = cli(1, calc, request);
  assert.deepEqual(results, [["semaprax.contract.v1", 1], "3"]);
  const report = join(dir, "report");
  writeFileSync(report, bytes);
  assert.deepEqual(cli(1, calc, request, "--verify", report,
    "--max-bytes", String(bytes.length)).bytes, bytes);
  assert.equal(cli(2, calc, request + "\n", "--verify", report), "replay-mismatch");
  assert.equal(cli(2, calc, request, "--max-bytes", String(bytes.length - 1)), "budget-exceeded");
  writeFileSync(report, bytes.toString().replace('"3"', '"4"'));
  assert.equal(cli(2, calc, request, "--verify", report), "replay-mismatch");
  assert.equal(cli(2, calc, request, "--max-bytes", "0"), "usage");
  assert.equal(cli(2, calc, request, "--max-bytes", "1", "--max-bytes", "2"), "usage");
});
test("tampered artifacts and replaced bindings are refused before invocation", () => {
  for (const name of ["app.wasm", "semaprax.bindings.js", "semaprax.js", "index.html"]) {
    const path = join(calc, name), original = readFileSync(path);
    try {
      appendFileSync(path, "\nthrow new Error('must never be loaded');\n");
      assert.equal(cli(2, calc, yes), "artifact-mismatch");
    } finally { writeFileSync(path, original); }
  }
  const link = join(dir, "alias");
  symlinkSync(calc, link);
  assert.equal(cli(2, link, yes), "package-invalid");
  const path = join(calc, manifest);
  const doc = JSON.parse(readFileSync(path));
  doc.artifacts[0].path = "../outside";
  writeFileSync(path, JSON.stringify(doc) + "\n");
  assert.equal(cli(2, calc, yes), "package-invalid");
});

const identity = (type, values) => JSON.stringify(["id." + type, values.map(value => [value])]);

test("wide signed, byte and scalar lanes keep exact bounds", () => {
  for (const [type, ok, bad] of [
    ["i32", [-2147483648, 0, 2147483647], [-2147483649, 2147483648, "0", true, 0.1]],
    ["u8", [0, 255], [-1, 256, "1"]],
    ["char", [0, 0xd7ff, 0xe000, 0x1f642, 0x10ffff], [-1, 0xd800, 0xdfff, 0x110000, "a"]],
  ]) {
    assert.deepEqual(cli(0, wide, identity(type, ok)).results, ok);
    for (const value of bad) {
      assert.equal(cli(2, wide, identity(type, [...ok, value])), "argument-invalid");
    }
  }
  assert.equal(cli(2, wide, '["id.u8",[[-0]]]'), "request-invalid");
});

test("IEEE representations preserve signed zero, subnormals, infinities and canonical NaN", () => {
  for (const [type, ok, bad] of [
    ["f32", ["00000000", "80000000", "00000001", "7f7fffff", "7f800000", "ff800000", "7fc00000"],
      ["7fc00001", "ffc00000", "7f800001", "8000000", "7FC00000", "0x000000", 1]],
    ["f64", ["0000000000000000", "8000000000000000", "0000000000000001", "3fb999999999999a",
      "7fefffffffffffff", "7ff0000000000000", "fff0000000000000", "7ff8000000000000"],
      ["7ff8000000000001", "fff8000000000000", "7ff0000000000001", "00000000", null]],
  ]) {
    assert.deepEqual(cli(0, wide, identity(type, ok)).results, ok);
    for (const value of bad) {
      assert.equal(cli(2, wide, identity(type, [...ok, value])), "argument-invalid");
    }
  }
});

test("mixed scalar calls authenticate every argument and the exact reply", () => {
  const values = ["-9223372036854775808", -1, 0x1f642, 255, "3f000000", "8000000000000000"];
  const request = JSON.stringify(["id.mixed", [[true, ...values], [false, ...values]]]);
  const { bytes, results } = cli(0, wide, request);
  assert.deepEqual(results, ["8000000000000000", "4004000000000000"]);
  const report = join(dir, "wide-replay");
  writeFileSync(report, bytes);
  assert.deepEqual(cli(0, wide, request, "--verify", report).bytes, bytes);
  assert.equal(cli(2, wide, request.replace("3f000000", "00000000"), "--verify", report), "replay-mismatch");
  assert.equal(cli(2, wide, request.replace("3f000000", "0000")), "argument-invalid");
});
