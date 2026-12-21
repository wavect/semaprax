// Run a trusted compiler and its fresh native and web builds in private scratch.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { isAbsolute, join } from "node:path";
import { pathToFileURL } from "node:url";

const { SPX, TMPDIR } = process.env;
assert.ok(SPX && TMPDIR && isAbsolute(SPX) && isAbsolute(TMPDIR),
  "Set SPX and TMPDIR to trusted absolute paths");
const project = import.meta.dirname;
const temp = mkdtempSync(join(TMPDIR, "signed-decimal-"));
const copy = join(temp, "project");
const entry = join(copy, "src/app.spx");

function run(tool, args, expected = 0) {
  const result = spawnSync(tool, args, { cwd: temp, encoding: "utf8", timeout: 60000 });
  assert.ifError(result.error);
  assert.equal(result.status, expected, result.stderr + result.stdout);
  return (result.stdout + result.stderr).trim();
}
const cli = (...args) => run(SPX, args);

function checkGraph() {
  cli("fmt", project, "--check");
  cli("check", project);
  assert.match(cli("test", project), /project tests passed/);
  const query = path => cli("query", path, "--id", "decimal.", "--json");
  const raw = query(project);
  const { schema, graph_revision, matches } = JSON.parse(raw);
  assert.equal(schema, "semaprax.project-query.v1");
  const rows = new Map(matches.map(row => [row.id, row]));
  for (const row of matches) {
    assert.equal(row.persistent, true);
    assert.deepEqual(row.effects, []);
  }
  for (const id of ["decimal.scan", "decimal.status", "decimal.value_or"]) {
    assert.equal(rows.get(id).module, "decimal.parse");
  }
  for (const id of ["decimal.app.main", "decimal.tests.main", "decimal.tests.endpoints"]) {
    assert.deepEqual(rows.get(id).calls, ["decimal.status", "decimal.value_or"]);
  }
  assert.deepEqual(rows.get("decimal.web.value_or_minus_one").calls, ["decimal.value_or"]);

  cpSync(join(project, "src"), join(copy, "src"), { recursive: true });
  cpSync(join(project, "semaprax.toml"), join(copy, "semaprax.toml"));
  cli("fmt", copy);
  assert.equal(query(copy), raw);
  const app = readFileSync(entry, "utf8");
  const bad = app.replace("value_or(input, 99)", "value_or(input, true)");
  writeFileSync(entry, bad);
  const error = JSON.parse(run(SPX, ["check", copy, "--json"], 1));
  assert.equal(error.code, "SPX-T205");
  assert.equal(error.path, "src/app.spx");
  assert.equal(bad.slice(error.location.start, error.location.end), "true");
  writeFileSync(entry, app);
  assert.equal(query(copy), raw);
  return graph_revision;
}

// Generate text *from* independent mathematical values. No parser computes
// expected digits, and no signed endpoint passes through floating point.
const min = -(1n << 63n);
const max = (1n << 63n) - 1n;
const cases = [];
function add(input, code, value = null) {
  const bytes = typeof input === "string" ? new TextEncoder().encode(input) : Uint8Array.from(input);
  cases.push({ bytes, code, value });
}
for (const n of [min - 1n, min, min + 1n, -1n, 0n, 1n, max - 1n, max, max + 1n]) {
  const code = n < min ? 5 : n > max ? 4 : 0;
  const padded = n < 0n ? "-000" + (-n) : "+000" + n;
  for (const text of [String(n), padded]) add(text, code, code ? null : n);
}
add("-0", 0, 0n);
add("-000", 0, 0n);
add("000", 0, 0n);
add("-1234567890123456789", 0, -1234567890123456789n);
add("9007199254740993", 0, 9007199254740993n);
add("+42", 0, 42n);
add("", 1);
add("+", 2);
add("-", 2);
for (const input of ["--1", "+-1", "1+", " 1", "1\n", "1_2", "1.0", "1e2", "0x1",
  "１２", "−1", [0], [49, 0, 50], [255, 49], [49, 128], (max + 1n) + "x", (min - 1n) + "x"]) {
  add(input, 3);
}
add("0".repeat(256) + "17", 0, 17n);
add("9".repeat(256), 4);
add("-" + "9".repeat(256), 5);
add("9".repeat(256) + "!", 3);

function checkEntry(path, name) {
  assert.equal(cli("run", path), "0", name + " interpreter");
  const binary = join(temp, name);
  cli("build", path, "--target", "native", "-o", binary);
  assert.equal(run(binary, []), "0", name + " native");
}

// Change only the caller in scratch. Each failed comparison returns the
// one-based vector index. Batches bound the compiler's live loan inventory.
function checkCallers() {
  const app = readFileSync(entry, "utf8");
  const header = app.slice(0, app.indexOf("fn main()"));
  const literal = n => n === min ? "(-9223372036854775807 - 1)" : String(n);
  const batch = 12;
  for (let start = 0; start < cases.length; start += batch) {
    let source = header + "fn main() -> i64\n{\n";
    for (const [i, { bytes, code, value }] of cases.slice(start, start + batch).entries()) {
      const data = Array.from(bytes, b => b + "u8").join(", ");
      source += `    let data${i} = [${data}];
    let input${i} = array_as_slice(data${i});
    if status(input${i}) != ${code} || value_or(input${i}, -1) != ${literal(value ?? -1n)} || value_or(input${i}, 42) != ${literal(value ?? 42n)} { return ${start + i + 1}; }
`;
    }
    writeFileSync(entry, source + "    0\n}\n");
    cli("fmt", copy);
    checkEntry(copy, "vectors-" + start);
  }
}

async function checkWasm() {
  const web = join(temp, "web");
  cli("build", project, "--target", "web", "-o", web);
  const binding = await import(pathToFileURL(join(web, "semaprax.bindings.js")));
  const wasm = new Uint8Array(readFileSync(join(web, "app.wasm")));
  const runtime = await binding.instantiate(wasm);
  let count = 0;
  function expect(bytes, code, value) {
    count++;
    assert.equal(runtime.call("decimal.status", bytes), BigInt(code), "status " + count);
    assert.equal(runtime.call("decimal.web.value_or_minus_one", bytes), value ?? -1n, "value " + count);
  }
  for (const { bytes, code, value } of cases) expect(bytes, code, value);
  for (let b = 0; b < 256; b++) {
    const digit = b >= 48 && b <= 57;
    expect(Uint8Array.of(49, b), digit ? 0 : 3, digit ? 10n + BigInt(b - 48) : null);
  }
  const long = new Uint8Array(65536).fill(48);
  long[long.length - 1] = 49;
  expect(long, 0, 1n);
  expect(long.fill(57), 4, null);
  long[long.length - 1] = 255;
  expect(long, 3, null);
  return count;
}

try {
  const graph = checkGraph();
  checkEntry(project, "example");
  checkCallers();
  console.log(JSON.stringify({ graph, shared: cases.length, wasm: await checkWasm() }));
} finally {
  rmSync(temp, { recursive: true, force: true });
}
