// Exercise checked source and fresh generated artifacts in private scratch.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { isAbsolute, join } from "node:path";
import { pathToFileURL } from "node:url";

const { SPX, TMPDIR } = process.env;
assert.ok(SPX && TMPDIR && isAbsolute(SPX) && isAbsolute(TMPDIR), "Set absolute SPX and TMPDIR");
const project = import.meta.dirname;
const temp = mkdtempSync(join(TMPDIR, "byte-search-"));
const copy = join(temp, "project");
const app = join(copy, "src/app.spx");
function run(tool, args, expected = 0) {
  const child = spawnSync(tool, args, { cwd: temp, encoding: "utf8", timeout: 60000 });
  assert.ifError(child.error);
  assert.equal(child.status, expected, child.stderr + child.stdout);
  return (child.stdout + child.stderr).trim();
}
const cli = (...args) => run(SPX, args);
const bytes = a => Uint8Array.from(a);
function oracle(input, start, needle) {
  if (needle.length > 256) return -2;
  if (start < 0 || start > input.length) return -1;
  for (let i = start; i + needle.length <= input.length; i++) {
    if (needle.every((value, j) => input[i + j] === value)) return i;
  }
  return -1;
}
const shared = [
  [[], 0, []], [[0, 255, 0, 255, 0], 0, [0, 255, 0]],
  [[0, 255, 0, 255, 0], 1, [0, 255, 0]], [[0, 255, 0, 255, 0], 3, [0, 255, 0]],
  [[128, 0, 255], 0, [0, 255]], [[255, 128], 0, [255, 128]],
  [[0, 1, 0, 1], 0, [1, 0, 1]], [[0], 1, []], [[0], 2, []],
  [[0], -1, []], [[0], 4294967295, [0]], [[1, 2], 0, [1, 2, 3]],
  [Array(256).fill(255), 0, Array(256).fill(255)],
  [[0], 0, Array(257).fill(0)], [[0], -1, Array(257).fill(0)],
].map(([input, start, needle]) => ({ input: bytes(input), start, needle: bytes(needle) }));

// Buffer.indexOf operates directly on bytes. Build the full set of spans
// independently of the checked implementation and its single-index API.
function fields(input, delimiter) {
  if (!delimiter.length) return {count: -3, at: () => [-3, -3]};
  if (delimiter.length > 256) return {count: -2, at: () => [-2, -2]};
  const data = Buffer.from(input);
  const spans = [];
  let start = 0;
  for (;;) {
    const end = data.indexOf(delimiter, start);
    spans.push([start, end < 0 ? data.length : end]);
    if (end < 0) break;
    start = end + delimiter.length;
  }
  return {count: spans.length, at: index => spans[index] ?? [-1, -1]};
}

const splits = [
  [[], [0]], [[0], [0]], [[1, 0, 0, 2, 0], [0]],
  [[0, 255, 0, 255, 0], [0, 255, 0]], [[1, 1, 1, 1, 1], [1, 1]],
  [[128, 255, 0, 255, 0, 254], [255, 0]], [[1, 2], [1, 2, 3]],
  [[0xc3, 0xa9, 0x61], [0xa9]], [[0], []], [[], []],
  [Array(256).fill(0), Array(256).fill(0)], [[255], Array(257).fill(255)],
].map(([input, delimiter]) => [bytes(input), bytes(delimiter)]);

function indices(count) {
  return [...Array.from({ length: Math.max(0, count) + 1 }, (_, i) => i), 0xffffffff];
}

function checkGraph() {
  cli("fmt", project, "--check");
  cli("check", project);
  assert.match(cli("test", project), /project tests passed/);
  const query = path => cli("query", path, "--id", "byte_search.", "--json");
  const raw = query(project);
  const graph = JSON.parse(raw);
  assert.equal(graph.schema, "semaprax.project-query.v1");
  const rows = new Map(graph.matches.map(row => [row.id, row]));
  for (const row of rows.values()) {
    assert.equal(row.persistent, true);
    assert.deepEqual(row.effects, []);
  }
  assert.equal(rows.get("byte_search.find").module, "byte_search.search");
  assert.deepEqual(rows.get("byte_search.app.main").calls, ["byte_search.find"]);
  assert.deepEqual(rows.get("byte_search.web.find").calls, ["byte_search.find"]);
  for (const id of ["field_count", "field_start", "field_end"]) {
    assert.equal(rows.get("byte_search." + id).module, "byte_search.search");
    if (id !== "field_count") {
      assert.deepEqual(rows.get("byte_search.web." + id).calls, ["byte_search." + id]);
    }
  }
  cpSync(join(project, "src"), join(copy, "src"), { recursive: true });
  cpSync(join(project, "semaprax.toml"), join(copy, "semaprax.toml"));
  cli("fmt", copy);
  assert.equal(query(copy), raw);
  const original = readFileSync(app, "utf8");
  const changed = original.replace("find(input, 0, needle)", "find(input, true, needle)");
  assert.notEqual(changed, original);
  writeFileSync(app, changed);
  const diagnostic = JSON.parse(run(SPX, ["check", copy, "--json"], 1));
  assert.equal(diagnostic.code, "SPX-T205");
  assert.equal(diagnostic.path, "src/app.spx");
  assert.equal(changed.slice(diagnostic.location.start, diagnostic.location.end), "true");
  writeFileSync(app, original);
  assert.equal(query(copy), raw);
  const tests = join(copy, "src/tests.spx");
  const originalTest = readFileSync(tests, "utf8");
  const invalid = originalTest.replace("field_start(input, 0, needle)", "field_start(input, true, needle)");
  assert.notEqual(invalid, originalTest);
  writeFileSync(tests, invalid);
  const error = JSON.parse(run(SPX, ["check", copy, "--json"], 1));
  assert.equal(error.code, "SPX-T205");
  assert.equal(error.path, "src/tests.spx");
  assert.equal(invalid.slice(error.location.start, error.location.end), "true");
  writeFileSync(tests, originalTest);
  assert.equal(query(copy), raw);
  return graph.graph_revision;
}

// Expected values are computed from plain JS byte comparisons, independent of
// the SEMAPRAX function. Each batch exercises an importing Project on both routes.
function checkInterpretedAndNative() {
  const original = readFileSync(app, "utf8");
  const header = original.slice(0, original.indexOf("fn main()"));
  for (let start = 0; start < shared.length; start += 8) {
    let source = header + "fn main() -> i64\n{\n";
    for (const [i, row] of shared.slice(start, start + 8).entries()) {
      const list = a => "[" + Array.from(a, b => b + "u8").join(", ") + "]";
      source += `    let input${i} = ${list(row.input)};\n    let needle${i} = ${list(row.needle)};\n`;
      source += `    let view${i} = array_as_slice(input${i});\n    let pattern${i} = array_as_slice(needle${i});\n`;
      source += `    if find(view${i}, ${row.start}, pattern${i}) != ${oracle(row.input, row.start, row.needle)} { return ${start + i + 1}; }\n`;
      if (row.input.length) source += `    let first${i} = match byte_get(view${i}, 0usize) { Option::Some { value } => i64_from_u8(value), Option::None {} => -1, };\n    if first${i} != ${row.input[0]} { return ${start + i + 1}; }\n`;
      if (row.needle.length) source += `    let first_needle${i} = match byte_get(pattern${i}, 0usize) { Option::Some { value } => i64_from_u8(value), Option::None {} => -1, };\n    if first_needle${i} != ${row.needle[0]} { return ${start + i + 1}; }\n`;
    }
    writeFileSync(app, source + "    0\n}\n");
    cli("fmt", copy);
    assert.equal(cli("run", copy), "0");
    const binary = join(temp, "native-" + start);
    cli("build", copy, "--target", "native", "-o", binary);
    assert.equal(run(binary, []), "0");
  }
}

function checkSplitPrograms() {
  const header = `module byte_search.app;
use function @id("byte_search.field_count") from byte_search.search as field_count;
use function @id("byte_search.field_start") from byte_search.search as field_start;
use function @id("byte_search.field_end") from byte_search.search as field_end;

@id("byte_search.app.main")
fn main() -> i64
{
`;
  const list = a => "[" + Array.from(a, b => b + "u8").join(", ") + "]";
  for (let start = 0; start < splits.length; start += 4) {
    let source = header;
    for (const [i, [input, delimiter]] of splits.slice(start, start + 4).entries()) {
      const expected = fields(input, delimiter);
      source += `    let data${i} = ${list(input)}; let sep${i} = ${list(delimiter)};\n`;
      source += `    let a${i} = array_as_slice(data${i}); let b${i} = array_as_slice(sep${i});\n`;
      source += `    if field_count(a${i}, b${i}) != ${expected.count} { return ${start + i + 1}; }\n`;
      for (const index of [-1, ...indices(expected.count)]) {
        const [left, right] = expected.at(index);
        source += `    if field_start(a${i}, ${index}, b${i}) != ${left} || field_end(a${i}, ${index}, b${i}) != ${right} { return ${start + i + 1}; }\n`;
      }
    }
    writeFileSync(app, source + "    0\n}\n");
    cli("fmt", copy);
    assert.equal(cli("run", copy), "0");
    const binary = join(temp, "split-" + start);
    cli("build", copy, "--target", "native", "-o", binary);
    assert.equal(run(binary, []), "0");
  }
}

async function checkWasm() {
  const web = join(temp, "web");
  cli("build", project, "--target", "web", "-o", web);
  const binding = await import(pathToFileURL(join(web, "semaprax.bindings.js")));
  const runtime = await binding.instantiate(new Uint8Array(readFileSync(join(web, "app.wasm"))));
  const word = n => { const out = new Uint8Array(4); new DataView(out.buffer).setUint32(0, n, true); return out; };
  let observations = 0;
  let splitCases = 0;
  function expectSplit(input, delimiter) {
    const expected = fields(input, delimiter);
    const before = input.slice();
    const separator = delimiter.slice();
    assert.equal(runtime.call("byte_search.field_count", input, delimiter), BigInt(expected.count));
    for (const index of indices(expected.count)) {
      const [left, right] = expected.at(index);
      assert.equal(runtime.call("byte_search.web.field_start", input, word(index), delimiter), BigInt(left));
      assert.equal(runtime.call("byte_search.web.field_end", input, word(index), delimiter), BigInt(right));
    }
    assert.deepEqual(input, before);
    assert.deepEqual(delimiter, separator);
    splitCases++;
  }
  function expect(input, start, needle) {
    const before = input.slice();
    const priorNeedle = needle.slice();
    assert.equal(runtime.call("byte_search.web.find", input, word(start), needle), BigInt(oracle(input, start, needle)));
    assert.deepEqual(input, before);
    assert.deepEqual(needle, priorNeedle);
    observations++;
  }
  // The web start is unsigned; negative direct-input semantics are tested above.
  for (const row of shared.filter(row => row.start >= 0)) expect(row.input, row.start, row.needle);
  for (const row of splits) expectSplit(...row);
  for (let byte = 0; byte < 256; byte++) {
    const input = bytes([0, byte, 255, byte, 0]);
    expectSplit(input, bytes([byte]));
    expectSplit(input, bytes([byte, 255]));
    for (const start of [0, 1, 2, 5, 6]) {
      expect(input, start, bytes([byte, 255]));
      expect(input, start, bytes([byte]));
      expect(input, start, bytes([]));
    }
  }
  expect(new Uint8Array(512), 0, bytes([...new Uint8Array(255), 1]));
  for (const size of [0, 1, 3, 5]) {
    assert.equal(runtime.call("byte_search.web.find", bytes([0]), new Uint8Array(size), bytes([0])), -1n);
    assert.equal(runtime.call("byte_search.web.find", bytes([0]), new Uint8Array(size), new Uint8Array(257)), -2n);
    for (const id of ["byte_search.web.field_start", "byte_search.web.field_end"]) {
      assert.equal(runtime.call(id, bytes([0]), new Uint8Array(size), bytes([0])), -1n);
      assert.equal(runtime.call(id, bytes([0]), new Uint8Array(size), new Uint8Array(257)), -2n);
      assert.equal(runtime.call(id, bytes([0]), new Uint8Array(size), bytes([])), -3n);
    }
  }
  return {wasm: observations, splitWasm: splitCases};
}

try {
  const graph = checkGraph();
  checkInterpretedAndNative();
  checkSplitPrograms();
  console.log(JSON.stringify({
    graph,
    interpreterAndNative: shared.length,
    allThree: shared.filter(row => row.start >= 0).length,
    splitInterpreterAndNative: splits.length,
    ...await checkWasm(),
    malformedWebWords: 32,
  }));
} finally {
  rmSync(temp, { recursive: true, force: true });
}
