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
  for (const id of ["decimal.scan", "decimal.status", "decimal.value_or", "decimal.radix_digit", "decimal.radix_scan_valid", "decimal.radix_status", "decimal.radix_value_or"]) {
    assert.equal(rows.get(id).module, "decimal.parse");
  }
  assert.deepEqual(rows.get("decimal.app.main").calls, ["decimal.radix_status", "decimal.radix_value_or", "decimal.status", "decimal.value_or"]);
  assert.deepEqual(rows.get("decimal.tests.main").calls, ["decimal.format.byte", "decimal.format.length", "decimal.radix_status", "decimal.radix_value_or", "decimal.status", "decimal.value_or"]);
  assert.deepEqual(rows.get("decimal.tests.endpoints").calls, ["decimal.status", "decimal.value_or"]);
  assert.deepEqual(rows.get("decimal.web.radix_status").calls, ["decimal.radix_status"]);
  assert.deepEqual(rows.get("decimal.web.radix_value_or_minus_one").calls, ["decimal.radix_value_or"]);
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

// Build radix spellings from independent BigInt values. Upper/lower forms and
// invalid byte cases are explicit, not computed by the SEMAPRAX parser.
const radixCases = [];
function addRadix(input, radix, code, value = null) {
  const bytes = typeof input === "string" ? new TextEncoder().encode(input) : Uint8Array.from(input);
  radixCases.push({ bytes, radix, code, value });
}
for (const radix of [2, 3, 10, 16, 35, 36]) {
  for (const n of [min - 1n, min, min + 1n, -1n, 0n, 1n, max - 1n, max, max + 1n]) {
    const code = n < min ? 5 : n > max ? 4 : 0;
    const text = n.toString(radix);
    addRadix(text, radix, code, code ? null : n);
    addRadix(text.toUpperCase(), radix, code, code ? null : n);
  }
  addRadix("", radix, 1);
  addRadix("+", radix, 2);
  addRadix("-", radix, 2);
  addRadix("+0001", radix, 0, 1n);
  addRadix("-0000", radix, 0, 0n);
  addRadix((max + 1n).toString(radix) + "!", radix, 3);
  addRadix((min - 1n).toString(radix) + "!", radix, 3);
}
for (const [text, radix] of [["2", 2], ["g", 16], ["z", 35], ["0x1", 16], ["+ 1", 10], [[49, 255], 36]]) addRadix(text, radix, 3);
for (const radix of [-1, 0, 1, 37, 4294967295]) addRadix("!", radix, 6);
addRadix("z", 36, 0, 35n);
addRadix("Z", 36, 0, 35n);
addRadix("fF", 16, 0, 255n);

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

function checkRadixCallers() {
  const app = readFileSync(join(project, "src/app.spx"), "utf8");
  const header = app.slice(0, app.indexOf("fn main()"));
  const literal = n => n === min ? "(-9223372036854775807 - 1)" : String(n);
  const batch = 12;
  for (let start = 0; start < radixCases.length; start += batch) {
    let source = header + "fn main() -> i64\n{\n";
    for (const [i, { bytes, radix, code, value }] of radixCases.slice(start, start + batch).entries()) {
      const data = Array.from(bytes, b => b + "u8").join(", ");
      source += `    let data${i} = [${data}];
    let input${i} = array_as_slice(data${i});
    if radix_status(input${i}, ${radix}) != ${code} || radix_value_or(input${i}, ${radix}, -1) != ${literal(value ?? -1n)} || radix_value_or(input${i}, ${radix}, 42) != ${literal(value ?? 42n)} { return ${start + i + 1}; }
`;
    }
    writeFileSync(entry, source + "    0\n}\n");
    cli("fmt", copy);
    checkEntry(copy, "radix-vectors-" + start);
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
  const word = value => {
    const raw = new Uint8Array(4);
    new DataView(raw.buffer).setUint32(0, value, true);
    return raw;
  };
  for (const { bytes, radix, code, value } of radixCases) {
    assert.equal(runtime.call("decimal.web.radix_status", bytes, word(radix)), BigInt(code));
    assert.equal(runtime.call("decimal.web.radix_value_or_minus_one", bytes, word(radix)), value ?? -1n);
  }
  for (let radix = 2; radix <= 36; radix++) {
    for (const n of [min - 1n, min, min + 1n, max - 1n, max, max + 1n]) {
      const bytes = new TextEncoder().encode(n.toString(radix));
      const code = n < min ? 5n : n > max ? 4n : 0n;
      assert.equal(runtime.call("decimal.web.radix_status", bytes, word(radix)), code);
      assert.equal(runtime.call("decimal.web.radix_value_or_minus_one", bytes, word(radix)), code ? -1n : n);
    }
    for (let b = 0; b < 256; b++) {
      const digit = b >= 48 && b <= 57 ? b - 48 : b >= 65 && b <= 90 ? b - 55 : b >= 97 && b <= 122 ? b - 87 : -1;
      const valid = digit >= 0 && digit < radix;
      const bytes = Uint8Array.of(49, b);
      assert.equal(runtime.call("decimal.web.radix_status", bytes, word(radix)), valid ? 0n : 3n);
      assert.equal(runtime.call("decimal.web.radix_value_or_minus_one", bytes, word(radix)), valid ? BigInt(radix + digit) : -1n);
    }
  }
  for (const size of [0, 1, 3, 5]) {
    assert.equal(runtime.call("decimal.web.radix_status", Uint8Array.of(49), new Uint8Array(size)), 6n);
    assert.equal(runtime.call("decimal.web.radix_value_or_minus_one", Uint8Array.of(49), new Uint8Array(size)), -1n);
  }
  for (let b = 0; b < 256; b++) {
    const digit = b >= 48 && b <= 57;
    expect(Uint8Array.of(49, b), digit ? 0 : 3, digit ? 10n + BigInt(b - 48) : null);
  }
  // Both slices share the binding's 64 KiB input budget.
  const longRadix = new Uint8Array(65536 - 4).fill(48);
  assert.throws(() => runtime.call("decimal.web.radix_status", new Uint8Array(longRadix.length + 1), word(2)),
    { domain: "semaprax.data-adapter.v1", code: 11 });
  longRadix[longRadix.length - 1] = 49;
  assert.equal(runtime.call("decimal.web.radix_status", longRadix, word(2)), 0n);
  assert.equal(runtime.call("decimal.web.radix_value_or_minus_one", longRadix, word(2)), 1n);
  longRadix.fill(90);
  assert.equal(runtime.call("decimal.web.radix_status", longRadix, word(36)), 4n);
  longRadix[longRadix.length - 1] = 255;
  assert.equal(runtime.call("decimal.web.radix_status", longRadix, word(36)), 3n);
  assert.equal(runtime.call("decimal.web.radix_status", longRadix, word(1)), 6n);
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
  checkRadixCallers();
  console.log(JSON.stringify({ graph, shared: cases.length, radix: radixCases.length, wasm: await checkWasm() }));
} finally {
  rmSync(temp, { recursive: true, force: true });
}
