// Independent strict oracle over byte arrays; all artifacts are fresh and private.
import assert from "node:assert/strict";
import {encode, decode} from "./bytes.mjs";
import { spawnSync } from "node:child_process";
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { isAbsolute, join } from "node:path";
import { pathToFileURL } from "node:url";
const { SPX, TMPDIR } = process.env;
assert.ok(SPX && TMPDIR && isAbsolute(SPX) && isAbsolute(TMPDIR), "absolute SPX and TMPDIR required");
const project = import.meta.dirname;
const temp = mkdtempSync(join(TMPDIR, "base64url-"));
function run(tool, args, expected = 0) {
  const child = spawnSync(tool, args, { cwd: temp, encoding: "utf8", timeout: 60000 });
  assert.ifError(child.error); assert.equal(child.status, expected, child.stderr + child.stdout);
  return (child.stdout + child.stderr).trim();
}
const cli = (...args) => run(SPX, args);
const word = n => { const out = new Uint8Array(4); new DataView(out.buffer).setUint32(0, n, true); return out; };
const enc = new TextEncoder();
function referenceStatus(input) {
  if (input.length > 1024) return 1;
  const s = Array.from(input, x => String.fromCharCode(x)).join("");
  if (!/^[A-Za-z0-9_-]*$/.test(s)) return 2;
  if (s.length % 4 === 1) return 3;
  const bytes = Buffer.from(s, "base64url");
  return bytes.toString("base64url") === s ? 0 : 4;
}
const fixtures = [[], [0], [255], [255, 255], [0, 0, 0], [0, 1, 2, 253, 254, 255], Array.from({length: 256}, (_, i) => i)].map(x => Uint8Array.from(x));
const invalid = ["A", "_x", "__9", "AA=", "a+", "a/", "a\\n", "AA\n", "AA\r", " ", "é"].map(x => enc.encode(x));
function hosted() {
  const copy = join(temp, "hosted.spx");
  const codec = readFileSync(join(project, "src/codec.spx"), "utf8");
  const bulk = readFileSync(join(project, "hosted.spx.inc"), "utf8");
  writeFileSync(copy, codec + "\n" + bulk + `
@id("base64url.app.main")
fn main() -> i64
{
    let data = [95u8, 95u8, 56u8];
    let buffer = bytes_set(bytes_zeroed(3usize), 2usize, 42u8);
    let decoded = decode_into(array_as_slice(data), buffer);
    let view = bytes_as_slice(decoded);
    if get(view, 0usize) == 255 && get(view, 1usize) == 255 && get(view, 2usize) == 42 { 0 } else { 1 }
}
`);
  cli("fmt", copy, "--check");
  assert.equal(cli("run", copy), "0");
  const binary = join(temp, "native-hosted");
  cli("build", copy, "--target", "native", "-o", binary);
  assert.equal(run(binary, []), "0");
}
function graph() {
  cli("fmt", project, "--check"); cli("check", project); assert.match(cli("test", project), /project tests passed/);
  const raw = cli("query", project, "--id", "base64url.", "--json");
  const doc = JSON.parse(raw); assert.equal(doc.schema, "semaprax.project-query.v1");
  const rows = new Map(doc.matches.map(r => [r.id, r]));
  for (const id of ["base64url.encode_len", "base64url.status", "base64url.decoded_len", "base64url.decode_byte", "base64url.encode_byte"]) {
    assert.equal(rows.get(id).persistent, true); assert.equal(rows.get(id).module, "base64url.codec"); assert.deepEqual(rows.get(id).effects, []);
  }
  const copy = join(temp, "copy"); cpSync(join(project, "src"), join(copy, "src"), { recursive: true }); cpSync(join(project, "semaprax.toml"), join(copy, "semaprax.toml"));
  cli("fmt", copy); assert.equal(cli("query", copy, "--id", "base64url.", "--json"), raw);
  const entry = join(copy, "src/app.spx"); const original = readFileSync(entry, "utf8");
  const bad = original.replace("encode_byte(input, 0)", "encode_byte(input, true)"); assert.notEqual(bad, original); writeFileSync(entry, bad);
  const diagnostic = JSON.parse(run(SPX, ["check", copy, "--json"], 1)); assert.equal(diagnostic.code, "SPX-T205"); assert.equal(bad.slice(diagnostic.location.start, diagnostic.location.end), "true");
  return doc.graph_revision;
}
function nativeAndInterpreter() {
  const copy = join(temp, "cases"); cpSync(join(project, "src"), join(copy, "src"), { recursive: true }); cpSync(join(project, "semaprax.toml"), join(copy, "semaprax.toml"));
  const entry = join(copy, "src/app.spx");
  const literal = a => "[" + Array.from(a, b => b + "u8").join(", ") + "]";
  for (const [index, input] of fixtures.slice(0, 6).entries()) {
    const encoded = Buffer.from(input).toString("base64url");
    const ascii = enc.encode(encoded);
    let source = 'module base64url.app;\nuse function @id("base64url.encode_len") from base64url.codec as encode_len;\nuse function @id("base64url.encode_byte") from base64url.codec as encode_byte;\nuse function @id("base64url.status") from base64url.codec as status;\nuse function @id("base64url.decoded_len") from base64url.codec as decoded_len;\nuse function @id("base64url.decode_byte") from base64url.codec as decode_byte;\n\n@id("base64url.app.main")\nfn main() -> i64\n{\n';
    source += `    let raw = ${literal(input)};\n    let encoded = ${literal(ascii)};\n    let view = array_as_slice(raw);\n    let text = array_as_slice(encoded);\n    let mut failed = 0;\n`;
    source += `    failed = failed + if encode_len(view) == ${ascii.length} && status(text) == 0 && decoded_len(text) == ${input.length} { 0 } else { 1 };\n`;
    for (let i = 0; i < ascii.length; i++) source += `    failed = failed + if encode_byte(view, ${i}) == ${ascii[i]} { 0 } else { 1 };\n`;
    for (let i = 0; i < input.length; i++) source += `    failed = failed + if decode_byte(text, ${i}) == ${input[i]} { 0 } else { 1 };\n`;
    source += "    failed\n}\n"; writeFileSync(entry, source); cli("fmt", copy); assert.equal(cli("run", copy), "0");
    const binary = join(temp, "native-" + index); cli("build", copy, "--target", "native", "-o", binary); assert.equal(run(binary, []), "0");
  }
  let negative = 'module base64url.app;\nuse function @id("base64url.status") from base64url.codec as status;\nuse function @id("base64url.decoded_len") from base64url.codec as decoded_len;\nuse function @id("base64url.decode_byte") from base64url.codec as decode_byte;\n\n@id("base64url.app.main")\nfn main() -> i64\n{\n';
  for (const [i, input] of invalid.entries()) {
    negative += `    let data${i} = ${literal(input)};\n    let input${i} = array_as_slice(data${i});\n`;
    negative += `    if status(input${i}) != ${referenceStatus(input)} || decoded_len(input${i}) != -1 || decode_byte(input${i}, 0) != -2 { return ${i + 1}; }\n`;
  }
  negative += "    0\n}\n";
  writeFileSync(entry, negative); cli("fmt", copy); assert.equal(cli("run", copy), "0");
  const binary = join(temp, "native-invalid"); cli("build", copy, "--target", "native", "-o", binary); assert.equal(run(binary, []), "0");
}
async function wasm() {
  const web = join(temp, "web"); cli("build", project, "--target", "web", "-o", web);
  const binding = await import(pathToFileURL(join(web, "semaprax.bindings.js")));
  const runtime = await binding.instantiate(new Uint8Array(readFileSync(join(web, "app.wasm"))));
  for (const input of [...fixtures, ...Array.from({length: 256}, (_, i) => Uint8Array.of(i))]) {
    const expected = enc.encode(Buffer.from(input).toString("base64url"));
    assert.deepEqual(encode(runtime, input), {status: 0, bytes: expected});
    assert.deepEqual(decode(runtime, expected), {status: 0, bytes: input});
    assert.equal(runtime.call("base64url.encode_len", input), BigInt(expected.length));
    const generated = new Uint8Array(expected.length);
    for (let i = 0; i < expected.length; i++) generated[i] = Number(runtime.call("base64url.web.encode_byte", input, word(i)));
    assert.deepEqual(generated, expected); assert.equal(runtime.call("base64url.status", generated), 0n);
    assert.equal(runtime.call("base64url.web.decoded_len", generated), BigInt(input.length));
    const decoded = new Uint8Array(input.length);
    for (let i = 0; i < input.length; i++) decoded[i] = Number(runtime.call("base64url.web.decode_byte", generated, word(i)));
    assert.deepEqual(decoded, input);
    assert.equal(runtime.call("base64url.error_index", generated), -1n);
    assert.equal(runtime.call("base64url.web.bulk_sum", generated), BigInt(input.reduce((sum, byte) => sum + byte, 0)));
    assert.equal(runtime.call("base64url.web.encode_byte", input, word(expected.length)), -1n);
    assert.equal(runtime.call("base64url.web.decode_byte", generated, word(input.length)), -1n);
  }
  for (const input of invalid) {
    const first = input.findIndex(b => !/[A-Za-z0-9_-]/.test(String.fromCharCode(b)));
    assert.deepEqual(decode(runtime, input), {status: referenceStatus(input), index: first < 0 ? input.length - 1 : first});
    assert.equal(runtime.call("base64url.error_index", input), BigInt(first < 0 ? input.length - 1 : first));
    assert.equal(runtime.call("base64url.status", input), BigInt(referenceStatus(input)));
    assert.equal(runtime.call("base64url.web.decoded_len", input), -1n);
    assert.equal(runtime.call("base64url.web.bulk_sum", input), -1n);
    assert.equal(runtime.call("base64url.web.decode_byte", input, word(0)), -2n);
  }
  for (const size of [0, 1, 3, 5]) {
    assert.equal(runtime.call("base64url.web.encode_byte", Uint8Array.of(1), new Uint8Array(size)), -1n);
    assert.equal(runtime.call("base64url.web.decode_byte", enc.encode("AA"), new Uint8Array(size)), -1n);
  }
  assert.equal(runtime.call("base64url.encode_len", new Uint8Array(768)), 1024n);
  const max = Uint8Array.from({length: 768}, (_,i) => i);
  const text = enc.encode(Buffer.from(max).toString("base64url"));
  assert.deepEqual(encode(runtime, max), {status: 0, bytes: text});
  assert.deepEqual(decode(runtime, text), {status: 0, bytes: max});
  assert.deepEqual(encode(runtime, new Uint8Array(769)), {status: 1, index: 768});
  assert.deepEqual(decode(runtime, new Uint8Array(1025)), {status: 1, index: 1024});
  assert.throws(() => decode(runtime, "AA"), TypeError);
  assert.equal(runtime.call("base64url.encode_len", new Uint8Array(769)), -2n);
  assert.equal(runtime.call("base64url.status", new Uint8Array(1025).fill(65)), 1n);
  assert.equal(runtime.call("base64url.error_index", new Uint8Array(1025).fill(65)), 1024n);
  assert.equal(runtime.call("base64url.status", new Uint8Array(1024).fill(65)), 0n);
}
try { hosted(); const revision = graph(); nativeAndInterpreter(); await wasm(); console.log(JSON.stringify({ revision, shortNative: 6, webFixtures: fixtures.length, alphabet: 256 })); }
finally { rmSync(temp, { recursive: true, force: true }); }
