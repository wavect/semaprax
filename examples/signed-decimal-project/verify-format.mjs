// Verify fresh source and generated packages with a trusted compiler in private scratch.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { isAbsolute, join } from "node:path";
import { pathToFileURL } from "node:url";

const { SPX, TMPDIR } = process.env;
assert.ok(SPX && TMPDIR && isAbsolute(SPX) && isAbsolute(TMPDIR), "Set absolute SPX and TMPDIR");
const project = import.meta.dirname;
const temp = mkdtempSync(join(TMPDIR, "radix-format-"));
const copy = join(temp, "project");
const app = join(copy, "src/app.spx");
const min = -(1n << 63n);
const max = (1n << 63n) - 1n;
const values = [min, min + 1n, -65537n, -37n, -1n, 0n, 1n, 35n, 36n, 65537n, max - 1n, max];
const encoder = new TextEncoder();
const literal = n => n === min ? "(-9223372036854775807 - 1)" : String(n);
function run(tool, args, expected = 0) {
  const child = spawnSync(tool, args, { cwd: temp, encoding: "utf8", timeout: 60000 });
  assert.ifError(child.error);
  assert.equal(child.status, expected, child.stderr + child.stdout);
  return (child.stdout + child.stderr).trim();
}
const cli = (...args) => run(SPX, args);
function word(n) {
  const out = new Uint8Array(4);
  new DataView(out.buffer).setUint32(0, n, true);
  return out;
}

function checkGraph() {
  cli("fmt", project, "--check");
  cli("check", project);
  const raw = cli("query", project, "--id", "decimal.", "--json");
  const graph = JSON.parse(raw);
  assert.equal(graph.schema, "semaprax.project-query.v1");
  const rows = new Map(graph.matches.map(row => [row.id, row]));
  for (const id of ["decimal.format.length", "decimal.format.byte"]) {
    assert.equal(rows.get(id).module, "decimal.format");
    assert.equal(rows.get(id).persistent, true);
    assert.deepEqual(rows.get(id).effects, []);
  }
  assert.ok(rows.get("decimal.web.format_length").calls.includes("decimal.format.length"));
  assert.ok(rows.get("decimal.web.format_byte").calls.includes("decimal.format.byte"));
  cpSync(join(project, "src"), join(copy, "src"), { recursive: true });
  cpSync(join(project, "semaprax.toml"), join(copy, "semaprax.toml"));
  cli("fmt", copy);
  assert.equal(cli("query", copy, "--id", "decimal.", "--json"), raw);
  const source = readFileSync(app, "utf8");
  const bad = source.replace("format_byte(value_or(value, 0), radix_param(radix), radix_param(index))", "format_byte(value_or(value, 0), true, radix_param(index))");
  assert.notEqual(source, bad);
  writeFileSync(app, bad);
  const diag = JSON.parse(run(SPX, ["check", copy, "--json"], 1));
  assert.equal(diag.code, "SPX-T205");
  assert.equal(diag.path, "src/app.spx");
  assert.equal(bad.slice(diag.location.start, diag.location.end), "true");
  writeFileSync(app, source);
  return graph.graph_revision;
}

// Expected bytes come from BigInt, never from the implementation under test.
function checkInterpretedAndNative() {
  const source = readFileSync(app, "utf8");
  const header = source.slice(0, source.indexOf("fn main()"));
  const cases = [];
  for (const radix of [2, 3, 10, 16, 35, 36]) {
    for (const value of [min, -1n, 0n, 1n, max]) cases.push({ value, radix });
  }
  const batch = 4;
  for (let start = 0; start < cases.length; start += batch) {
    let body = header + "fn main() -> i64\n{\n    let mut failed = 0;\n";
    for (const [i, {value, radix}] of cases.slice(start, start + batch).entries()) {
      const digits = encoder.encode(value.toString(radix));
      const n = literal(value);
      body += `    let text${i} = [${Array.from(digits, b => b + "u8").join(", ")}];\n`;
      body += `    let slice${i} = array_as_slice(text${i});\n`;
      body += `    failed = failed + if format_length(${n}, ${radix}) != ${digits.length} || format_byte(${n}, ${radix}, -1) != -1 || format_byte(${n}, ${radix}, ${digits.length}) != -1 || radix_status(slice${i}, ${radix}) != 0 || radix_value_or(slice${i}, ${radix}, 0) != ${n} { 1 } else { 0 };\n`;
      for (let j = 0; j < digits.length; j++) {
        body += `    failed = failed + if format_byte(${n}, ${radix}, ${j}) != ${digits[j]} { 1 } else { 0 };\n`;
      }
    }
    body += "    failed = failed + if format_length(1, 1) != -2 || format_byte(1, 37, 0) != -2 || format_byte(1, 1, -1) != -2 { 1 } else { 0 };\n    failed\n}\n";
    writeFileSync(app, body);
    cli("fmt", copy);
    assert.equal(cli("run", copy), "0");
    const binary = join(temp, "native-" + start);
    cli("build", copy, "--target", "native", "-o", binary);
    assert.equal(run(binary, []), "0");
  }
  return cases.length;
}

async function checkWasm() {
  const web = join(temp, "web");
  cli("build", project, "--target", "web", "-o", web);
  const binding = await import(pathToFileURL(join(web, "semaprax.bindings.js")));
  const runtime = await binding.instantiate(new Uint8Array(readFileSync(join(web, "app.wasm"))));
  let count = 0;
  for (let radix = 2; radix <= 36; radix++) {
    for (const value of values) {
      const valueBytes = encoder.encode(String(value));
      const radixBytes = word(radix);
      const expected = encoder.encode(value.toString(radix));
      assert.equal(runtime.call("decimal.web.format_length", valueBytes, radixBytes), BigInt(expected.length));
      const actual = new Uint8Array(expected.length);
      for (let index = 0; index < actual.length; index++) {
        const byte = runtime.call("decimal.web.format_byte", valueBytes, radixBytes, word(index));
        assert.equal(byte, BigInt(expected[index]));
        actual[index] = Number(byte);
      }
      assert.equal(runtime.call("decimal.web.format_byte", valueBytes, radixBytes, word(expected.length)), -1n);
      assert.equal(runtime.call("decimal.web.radix_status", actual, radixBytes), 0n);
      assert.equal(runtime.call("decimal.web.radix_value_or_minus_one", actual, radixBytes), value);
      count++;
    }
  }
  for (const radix of [0, 1, 37, 0xffffffff]) {
    assert.equal(runtime.call("decimal.web.format_length", encoder.encode("1"), word(radix)), -2n);
    assert.equal(runtime.call("decimal.web.format_byte", encoder.encode("1"), word(radix), word(0)), -2n);
  }
  for (const n of [0, 1, 3, 5]) {
    assert.equal(runtime.call("decimal.web.format_length", encoder.encode("1"), new Uint8Array(n)), -2n);
    assert.equal(runtime.call("decimal.web.format_byte", encoder.encode("1"), word(10), new Uint8Array(n)), -1n);
  }
  for (const invalid of ["", "+", "1x", "9223372036854775808"]) {
    assert.equal(runtime.call("decimal.web.format_length", encoder.encode(invalid), word(10)), -3n);
    assert.equal(runtime.call("decimal.web.format_byte", encoder.encode(invalid), word(1), word(0)), -3n);
  }
  return count;
}

try {
  const graph = checkGraph();
  const shared = checkInterpretedAndNative();
  console.log(JSON.stringify({ graph, shared, wasm: await checkWasm() }));
} finally {
  rmSync(temp, { recursive: true, force: true });
}
