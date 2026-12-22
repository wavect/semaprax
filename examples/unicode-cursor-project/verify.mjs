// Use a trusted compiler and private scratch. Only a fresh generated binding
// from this checkout is loaded. No archived package selects code to run.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { isAbsolute, join } from "node:path";
import { pathToFileURL } from "node:url";

const { SPX, TMPDIR } = process.env;
assert.ok(SPX && TMPDIR && isAbsolute(SPX) && isAbsolute(TMPDIR),
  "Set SPX and TMPDIR to trusted absolute paths");
const project = import.meta.dirname;
const temp = mkdtempSync(join(TMPDIR, "unicode-cursor-"));

function run(tool, args, expected = 0) {
  const result = spawnSync(tool, args, {
    cwd: temp, encoding: "utf8", timeout: 60000, maxBuffer: 1 << 20,
  });
  assert.ifError(result.error);
  assert.equal(result.status, expected, result.stderr + result.stdout);
  return result.stdout + result.stderr;
}
const cli = (...args) => run(SPX, args);

function checkProject() {
  cli("fmt", project, "--check");
  cli("check", project);
  assert.equal(cli("run", project).trim(), "0");
  assert.match(cli("test", project), /project tests passed/);
  const query = () => cli("query", project, "--id", "unicode.", "--json");
  const raw = query();
  const { schema, graph_revision: revision, matches } = JSON.parse(raw);
  assert.equal(schema, "semaprax.project-query.v1");
  assert.match(revision, /^sha256:[a-f0-9]{64}$/);
  const rows = new Map(matches.map(row => [row.id, row]));
  assert.equal(rows.size, matches.length);
  for (const row of matches) {
    assert.equal(row.persistent, true);
    assert.deepEqual(row.effects, []);
  }
  assert.deepEqual(rows.get("unicode.scan").calls, ["std.data.json.utf8.scalar_at"]);
  // Project query reports cross-module edges. Check each consumer's imports.
  for (const method of ["byte_at", "scalar_at", "byte_offset", "scalar_offset", "find", "find_text",
    "scalar_width", "scalar_byte", "utf16_offset", "byte_from_utf16"]) {
    assert.equal(rows.get("unicode." + method).module, "unicode.cursor");
    assert.deepEqual(rows.get("unicode.web." + method).calls, ["unicode." + method]);
  }
  assert.equal(rows.get("unicode.utf16_count").module, "unicode.cursor");
  assert.deepEqual(rows.get("unicode.app.main").calls, [
    "unicode.byte_offset", "unicode.count", "unicode.find", "unicode.find_text",
  ]);

  const copy = join(temp, "project");
  cpSync(join(project, "src"), join(copy, "src"), { recursive: true });
  cpSync(join(project, "semaprax.toml"), join(copy, "semaprax.toml"));
  cli("fmt", copy);
  cli("fmt", copy, "--check");
  assert.equal(cli("query", copy, "--id", "unicode.", "--json"), raw);
  const entry = join(copy, "src", "app.spx");
  const bad = readFileSync(entry, "utf8").replace("find(input, 1, 65)", "find(input, true, 65)");
  writeFileSync(entry, bad);
  const error = JSON.parse(run(SPX, ["check", copy, "--json"], 1));
  assert.equal(error.code, "SPX-T205");
  assert.equal(error.path, "src/app.spx");
  assert.equal(bad.slice(error.location.start, error.location.end), "true");
  assert.equal(query(), raw);

  const native = join(temp, "example");
  cli("build", project, "--target", "native", "-o", native);
  assert.equal(run(native, []).trim(), "0");
  checkNativeCases(copy, join(temp, "generated-cases"));
  checkScalarPrograms(copy);
  return revision;
}

// TextEncoder would silently substitute U+FFFD for surrogates. Reject them
// explicitly before asking it for the independent UTF-8 bytes.
function referenceScalar(point) {
  if (point < 0 || point > 0x10ffff || (point >= 0xd800 && point <= 0xdfff)) return null;
  return new TextEncoder().encode(String.fromCodePoint(point));
}

const scalarCases = [0, 1, 0x7f, 0x80, 0x301, 0x7ff, 0x800, 0x20ac,
  0xd7ff, 0xd800, 0xdbff, 0xdc00, 0xdfff, 0xe000, 0xfeff, 0xfffd, 0xffff,
  0x10000, 0x1f642, 0x10ffff, 0x110000, 0xffffffff];
const signedCases = [...scalarCases, -1, -(1n << 63n), (1n << 63n) - 1n];

function checkScalarPrograms(copy) {
  const entry = join(copy, "src/app.spx");
  const header = `module unicode.app;
use function @id("unicode.scalar_width") from unicode.cursor as scalar_width;
use function @id("unicode.scalar_byte") from unicode.cursor as scalar_byte;

@id("unicode.app.main")
fn main() -> i64
{
`;
  const bad = header + "    scalar_byte(65, true)\n}\n";
  writeFileSync(entry, bad);
  const error = JSON.parse(run(SPX, ["check", copy, "--json"], 1));
  assert.equal(error.code, "SPX-T205");
  assert.equal(error.path, "src/app.spx");
  assert.equal(bad.slice(error.location.start, error.location.end), "true");
  const literal = n => n === -(1n << 63n) ? "(-9223372036854775807 - 1)" : String(n);
  for (let start = 0; start < signedCases.length; start += 10) {
    let body = header;
    for (const [i, point] of signedCases.slice(start, start + 10).entries()) {
      const expected = referenceScalar(point);
      const checks = [`scalar_width(${literal(point)}) == ${expected?.length ?? -2}`];
      for (const index of [-(1n << 63n), -1, 0, 1, 2, 3, 4, (1n << 63n) - 1n]) {
        const want = expected ? expected[index] ?? -1 : -2;
        checks.push(`scalar_byte(${literal(point)}, ${literal(index)}) == ${want}`);
      }
      body += `    if !(${checks.join(" && ")}) { return ${start + i + 1}; }\n`;
    }
    writeFileSync(entry, body + "    0\n}\n");
    cli("fmt", copy);
    assert.equal(cli("run", copy).trim(), "0");
    const binary = join(temp, "scalar-" + start);
    cli("build", copy, "--target", "native", "-o", binary);
    assert.equal(run(binary, []).trim(), "0");
  }
}

// Generate a separate importing entry from independent scalar-array expectations.
function checkNativeCases(copy, binary) {
  const encoder = new TextEncoder();
  const decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
  const cases = [
    // Input, search start, needle, UTF-16 position, byte offset.
    [encoder.encode("Aé🙂éé"), 0, encoder.encode("é🙂"), 3, 4],
    [encoder.encode("Aé🙂éé"), 2, encoder.encode("é"), 4, 7],
    [encoder.encode("aaaa"), 1, encoder.encode("aa"), 4, 4],
    [encoder.encode("é"), 1, encoder.encode("é"), 1, 2],
    [encoder.encode("abc"), -1, encoder.encode("a"), -1, -1],
    [Uint8Array.of(65, 255), 0, Uint8Array.of(65), 0, 0],
    [Uint8Array.of(65), 0, Uint8Array.of(65, 255), 0, 0],
    [encoder.encode("a"), 0, encoder.encode("a".repeat(256)), 2, 2],
    [encoder.encode("a"), 0, encoder.encode("a".repeat(257)), 9223372036854775807n, 9223372036854775807n],
  ];
  function reference(input, start, needle) {
    if (needle.length > 256) return -3;
    let source, search;
    try { source = Array.from(decoder.decode(input)); search = Array.from(decoder.decode(needle)); }
    catch { return -2; }
    if (start < 0 || start > source.length) return -1;
    for (let i = start; i + search.length <= source.length; i++) {
      if (search.every((c, j) => source[i + j] === c)) return i;
    }
    return -1;
  }
  let body = 'module unicode.app;\n';
  for (const method of ["find_text", "utf16_count", "byte_from_utf16", "utf16_offset"]) {
    body += `use function @id("unicode.${method}") from unicode.cursor as ${method};\n`;
  }
  body += '\n@id("unicode.app.main")\nfn main() -> i64\n{\n    let mut failed = 0;\n';
  const literal = bytes => '[' + Array.from(bytes, b => `${b}u8`).join(', ') + ']';
  for (const [i, [input, start, needle, units, offset]] of cases.entries()) {
    body += `    let input${i} = ${literal(input)};\n    let needle${i} = ${literal(needle)};\n`;
    body += `    let view${i} = array_as_slice(input${i});\n    let pattern${i} = array_as_slice(needle${i});\n`;
    body += `    failed = failed + if find_text(view${i}, ${start}, pattern${i}) == ${reference(input, start, needle)} { 0 } else { 1 };\n`;
    let text;
    try { text = decoder.decode(input); } catch { text = null; }
    body += `    failed = failed + if utf16_count(view${i}) == ${text?.length ?? -2} { 0 } else { 1 };\n`;
    // Include the middle of the emoji's surrogate pair, a split byte,
    // an end position, a negative position and an invalid suffix.
    const boundaries = text === null ? [] : prefixLengths(text, encoder);
    const byte = text === null ? -2 : boundaries.find(([u]) => u === units)?.[1] ?? -1;
    const unit = text === null ? -2 : boundaries.find(([, b]) => b === offset)?.[0] ?? -1;
    body += `    failed = failed + if byte_from_utf16(view${i}, ${units}) == ${byte} { 0 } else { 1 };\n`;
    body += `    failed = failed + if utf16_offset(view${i}, ${offset}) == ${unit} { 0 } else { 1 };\n`;
  }
  body += '    failed\n}\n';
  writeFileSync(join(copy, "src", "app.spx"), body);
  assert.equal(cli("run", copy).trim(), "0");
  cli("build", copy, "--target", "native", "-o", binary);
  assert.equal(run(binary, []).trim(), "0");
}

// JS iteration yields whole scalar values. String.length counts UTF-16 units.
function prefixLengths(text, encoder) {
  const rows = [[0, 0]];
  let prefix = "";
  for (const ch of text) {
    prefix += ch;
    rows.push([prefix.length, encoder.encode(prefix).length]);
  }
  return rows;
}

function word(n) {
  const bytes = new Uint8Array(4);
  new DataView(bytes.buffer).setUint32(0, n, true);
  return bytes;
}

function checkQueries(web, wasm) {
  const sha = bytes => "sha256:" + createHash("sha256").update(bytes).digest("hex");
  let requests = 0;
  function verify(input, expected) {
    requests++;
    const p = spawnSync(process.execPath, [join(project, "query.mjs"), web],
      { input, cwd: temp, encoding: "utf8", timeout: 10000 });
    assert.ifError(p.error);
    if (typeof expected === "string") {
      assert.equal(p.status, 2);
      assert.equal(p.stdout, "");
      assert.equal(p.stderr, expected + "\n");
    } else {
      assert.equal(p.status, 0, p.stderr);
      assert.equal(p.stderr, "");
      assert.equal(p.stdout, JSON.stringify({ request: sha(input), wasm: sha(wasm), results: expected }) + "\n");
    }
  }

  const sample = '["Aé🙂éé",["count","width",["byte",3],["find",2,233],["offset",3]]]';
  verify(sample, [6, 12, 240, 5, 7]);
  verify(sample + "\n", [6, 12, 240, 5, 7]);
  verify(JSON.stringify(["a😀b", ["utf16_count", ["byte_from_utf16", 2], ["byte_from_utf16", 3],
    ["utf16_offset", 5], ["utf16_offset", 4], ["utf16_offset", 6]]]), [4, -1, 5, 3, -1, 4]);
  verify(JSON.stringify(["a", ["utf16_count", ["utf16_offset", -1]]]), "invalid-question");
  verify(JSON.stringify(["a", [["byte_from_utf16", 4294967296]]]), "invalid-question");
  verify(JSON.stringify(["", [["scalar_width", 0x1f642], ["scalar_byte", 0x1f642, 3],
    ["scalar_byte", 65, 1], ["scalar_byte", 0, 0]]]), [4, 130, -1, 0]);
  for (const point of [-1, 1.5, 0xd800, 0xdfff, 0x110000]) {
    verify(JSON.stringify(["x", ["count", ["scalar_width", point]]]), "invalid-question");
    verify(JSON.stringify(["x", [["scalar_byte", point, 0]]]), "invalid-question");
  }
  verify(JSON.stringify(["Aé🙂éé", [["find_text", 0, "é🙂"], ["find_text", 2, "é"], ["find_text", 6, ""], ["find_text", 7, ""]]]), [1, 5, 6, -1]);
  verify(JSON.stringify(["aaaa", [["find_text", 1, "aa"]]]), [1]);
  verify(JSON.stringify(["a", [["find_text", 0, "a".repeat(257)]]]), "work-limit");
  verify(JSON.stringify(["a".repeat(300), [["find_text", 0, "a".repeat(128)]]]), "work-limit");
  verify(JSON.stringify(["a", [["find_text", 0, "\ud800"]]]), "invalid-question");
  verify(JSON.stringify(["\0😀", [["byte", 0], ["byte", 1], ["scalar_at", 1],
    ["scalar_offset", 2], ["scalar_offset", 5], ["offset", 2], ["byte", 4294967295]]]),
  [0, 240, 128512, -1, 2, 5, -1]);
  verify('["",["count",["offset",0],["scalar_at",0]]]', [0, 0, -1]);
  verify(JSON.stringify(["", Array(128).fill("count")]), Array(128).fill(0));
  for (const raw of ["", " " + sample, sample + "\r\n", sample + sample, "[]",
    Buffer.concat([Buffer.from('["'), Buffer.of(255), Buffer.from('",["count"]]')])]) {
    verify(raw, "invalid-frame");
  }
  for (const text of [null, "\ud800", "\udfff"]) {
    verify(JSON.stringify([text, ["count"]]), "invalid-text");
  }
  for (const q of [["offset"], ["byte", -1], ["find", 0, 0xd800], ["find", 2, 0x110000],
    ["byte", 1.5], ["byte", true], ["byte", "1"], ["offset", 4294967296], ["count"], "bad"]) {
    verify(JSON.stringify(["A", ["width", q]]), "invalid-question");
  }
  verify('["",[]]', "question-limit");
  verify(JSON.stringify(["x", Array(129).fill("width")]), "question-limit");
  verify(JSON.stringify(["é".repeat(2049), ["count"]]), "work-limit");
  verify(JSON.stringify(["x".repeat(4096), Array(9).fill("count")]), "work-limit");
  verify(" ".repeat(32769), "request-limit");
  const damaged = wasm.slice();
  damaged[damaged.length - 1] ^= 1;
  writeFileSync(join(web, "app.wasm"), damaged);
  verify(sample, "invalid-package");
  return requests;
}

async function differential() {
  const web = join(temp, "web");
  cli("build", project, "--target", "web", "-o", web);
  const binding = await import(pathToFileURL(join(web, "semaprax.bindings.js")));
  const wasm = new Uint8Array(readFileSync(join(web, "app.wasm")));
  const runtime = await binding.instantiate(wasm);
  let observations = 0;
  function expect(method, want, ...args) {
    const id = (method === "count" || method === "width" || method === "utf16_count"
      ? "unicode." : "unicode.web.") + method;
    const result = runtime.call(id, ...args);
    assert.equal(result, BigInt(want), id + " " + args.map(String).join(" / "));
    observations++;
    return Number(result);
  }

  const encoder = new TextEncoder();
  const decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
  const values = [
    "", "\0", "banana", "\ufeffA", "A😀A\u0301", "é", "e\u0301", "👍🏽", "👩‍💻",
    String.fromCodePoint(0x7f, 0x80, 0x7ff, 0x800, 0xd7ff, 0xe000, 0xffff, 0x10000, 0x10ffff),
  ];
  let utf16Boundaries = 0;
  for (const value of values) {
    const bytes = encoder.encode(value);
    const chars = Array.from(decoder.decode(bytes));
    const points = chars.map(ch => ch.codePointAt(0));
    const starts = [0];
    for (const ch of chars) starts.push(starts.at(-1) + encoder.encode(ch).length);
    for (const needle of ["", "a", "aa", "é", "🙂", "A😀", "e\u0301", "missing"]) {
      const target = Array.from(needle);
      for (const pos of [...Array(points.length + 2).keys(), 0xffffffff]) {
        let expected = -1;
        if (pos <= chars.length) {
          for (let i = pos; i + target.length <= chars.length; i++) {
            if (target.every((c, j) => chars[i + j] === c)) { expected = i; break; }
          }
        }
        expect("find_text", expected, bytes, word(pos), encoder.encode(needle));
      }
    }
    expect("count", points.length, bytes);
    expect("width", bytes.length, bytes);
    expect("utf16_count", value.length, bytes);
    const boundaries = prefixLengths(value, encoder);
    for (const units of [...Array(value.length + 2).keys(), 0xffffffff]) {
      const expected = boundaries.find(([u]) => u === units)?.[1] ?? -1;
      const at = expect("byte_from_utf16", expected, bytes, word(units));
      if (at >= 0) {
        expect("utf16_offset", units, bytes, word(at));
        utf16Boundaries++;
      }
    }
    for (const offset of [...Array(bytes.length + 2).keys(), 0xffffffff]) {
      expect("byte_at", bytes[offset] ?? -1, bytes, word(offset));
      expect("scalar_offset", starts.indexOf(offset), bytes, word(offset));
      const expected = boundaries.find(([, b]) => b === offset)?.[0] ?? -1;
      expect("utf16_offset", expected, bytes, word(offset));
    }
    for (const pos of [...Array(points.length + 2).keys(), 0xffffffff]) {
      expect("byte_offset", starts[pos] ?? -1, bytes, word(pos));
      expect("scalar_at", points[pos] ?? -1, bytes, word(pos));
      for (const cp of new Set([...points, 65, 0xd800, 0x110000])) {
        expect("find", points.indexOf(cp, pos), bytes, word(pos), word(cp));
      }
    }
  }

  // Reject truncated, overlong, surrogate and out-of-range sequences even
  // when a requested match precedes the malformed suffix.
  const bad = [
    ...Array.from({ length: 128 }, (_, i) => [128 + i]),
    [0xc0, 0x80], [0xe0, 0x80, 0x80], [0xf0, 0x80, 0x80, 0x80],
    [0xe2, 0x82], [0xf0, 0x9f, 0x98], [0xed, 0xa0, 0x80],
    [0xed, 0xbf, 0xbf], [0xf4, 0x90, 0x80, 0x80], [0xe2, 0x41, 0xac],
  ];
  for (const suffix of bad) {
    const bytes = Uint8Array.of(65, ...suffix);
    assert.throws(() => decoder.decode(bytes), TypeError);
    expect("find_text", -2, bytes, word(0), encoder.encode("A"));
    expect("find_text", -2, encoder.encode("A"), word(0), bytes);
    expect("count", -2, bytes);
    expect("utf16_count", -2, bytes);
    for (const pos of [0, 0xffffffff]) {
      expect("byte_from_utf16", -2, bytes, word(pos));
      expect("utf16_offset", -2, bytes, word(pos));
    }
    expect("width", bytes.length, bytes);
    expect("byte_at", suffix[0], bytes, word(1));
    expect("scalar_offset", -2, bytes, word(0));
    expect("byte_offset", -2, bytes, word(0));
    expect("scalar_at", -2, bytes, word(0));
    expect("find", -2, bytes, word(0), word(65));
    expect("find", -2, bytes, word(0xffffffff), word(65));
  }
  for (const n of [0, 1, 3, 5]) {
    const malformed = new Uint8Array(n);
    const text = Uint8Array.of(0);
    expect("byte_at", -1, text, malformed);
    expect("byte_offset", -1, text, malformed);
    expect("byte_from_utf16", -1, text, malformed);
    expect("utf16_offset", -1, text, malformed);
    expect("find", -1, text, word(0), malformed);
  }
  expect("find_text", 0, encoder.encode("a".repeat(256)), word(0), encoder.encode("a".repeat(256)));
  expect("find_text", -3, encoder.encode("a"), word(0), encoder.encode("a".repeat(257)));
  expect("find_text", -3, Uint8Array.of(255), word(0), encoder.encode("a".repeat(257)));
  expect("find_text", -1, encoder.encode("abc"), new Uint8Array(3), encoder.encode("a"));
  expect("scalar_at", 0x1f600, encoder.encode("😀"), word(0));
  const points = new Set(scalarCases);
  for (let value = 0xd800; value <= 0xdfff; value++) points.add(value);
  for (let value = 0; value <= 0x10ffff; value += 1021) points.add(value);
  let roundTrips = 0;
  for (const point of points) {
    const expected = referenceScalar(point);
    expect("scalar_width", expected?.length ?? -2, word(point));
    if (expected) {
      const output = new Uint8Array(expected.length);
      for (let i = 0; i < output.length; i++) {
        const value = runtime.call("unicode.web.scalar_byte", word(point), word(i));
        assert.equal(value, BigInt(expected[i]));
        output[i] = Number(value);
        observations++;
      }
      expect("scalar_at", point, output, word(0));
      expect("count", 1, output);
      roundTrips++;
    }
    expect("scalar_byte", expected ? -1 : -2, word(point), word(expected?.length ?? 0));
    expect("scalar_byte", expected ? -1 : -2, word(point), word(0xffffffff));
  }
  for (const size of [0, 1, 3, 5]) {
    const invalid = new Uint8Array(size);
    expect("scalar_width", -2, invalid);
    expect("scalar_byte", -2, invalid, word(0));
    expect("scalar_byte", -1, word(65), invalid);
    expect("scalar_byte", -2, word(0xd800), invalid);
  }
  const requests = checkQueries(web, wasm);
  return { valid: values.length, malformed: bad.length, observations, requests, utf16Boundaries,
    nativeAndInterpretedScalars: signedCases.length, webScalars: points.size, roundTrips,
    wasm: runtime.wasmSha256 };
}

try {
  const graph = checkProject();
  console.log(JSON.stringify({ graph, ...await differential() }));
} finally {
  rmSync(temp, { recursive: true, force: true });
}
