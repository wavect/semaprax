// Opt-in Node host for trusted local public scalar packages.
import { createHash } from "node:crypto";
import { closeSync, constants, fstatSync, lstatSync, openSync, readSync, readdirSync } from "node:fs";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const USAGE = "node scalar_batch.mjs PACKAGE [--verify FILE] [--max-bytes N]";
const LIMIT = 65536;
const MANIFEST = "semaprax.scalar-exports.json";
const FILES = [
  "app.wasm", "index.html", "package.json", "semaprax.bindings.d.ts",
  "semaprax.bindings.js", "semaprax.js",
];
const inventory = [...FILES, MANIFEST].sort();
const digest = bytes => "sha256:" + createHash("sha256").update(bytes).digest("hex");
const wire = obj => Buffer.from(JSON.stringify(obj) + "\n");
const validId = id => typeof id === "string" && /^[a-z0-9._-]{1,128}$/.test(id);

class Refusal extends Error {}
function check(ok, code = "package-invalid") {
  if (!ok) throw new Refusal(code);
}

function options([path, ...args]) {
  check(path && !path.startsWith("-") && args.length % 2 === 0, "usage");
  let budget, verify;
  for (let i = 0; i < args.length; i += 2) {
    const key = args[i], value = args[i + 1];
    if (key === "--verify" && !verify && value && !value.startsWith("-")) {
      verify = value;
    } else if (key === "--max-bytes" && !budget && /^[1-9][0-9]{0,4}$/.test(value)) {
      budget = Number(value);
      check(budget <= LIMIT, "usage");
    } else throw new Refusal("usage");
  }
  return { path: resolve(path), budget: budget ?? LIMIT, verify };
}

function read(path, limit) {
  const { O_RDONLY, O_NOFOLLOW, O_NONBLOCK } = constants;
  check(O_NOFOLLOW && O_NONBLOCK, "unsupported-platform");
  const fd = openSync(path, O_RDONLY | O_NOFOLLOW | O_NONBLOCK);
  try {
    const stat = fstatSync(fd);
    check(stat.isFile() && stat.size <= limit, "file-refused");
    const b = Buffer.alloc(stat.size + 1);
    let at = 0;
    while (at < b.length) {
      const n = readSync(fd, b, at, b.length - at, null);
      if (n === 0) break;
      at += n;
    }
    check(at === stat.size, "file-drift");
    return b.subarray(0, at);
  } finally {
    closeSync(fd);
  }
}

// Require a single compact JSON spelling. Comparing bytes rejects duplicate
// keys, invalid UTF-8, numeric coercion and trailing frames.
function parse(bytes, code, optionalLF = false) {
  try {
    const obj = JSON.parse(bytes.toString("utf8"));
    const encoded = wire(obj);
    if (bytes.equals(encoded) || (optionalLF && bytes.equals(encoded.subarray(0, -1)))) return obj;
  } catch { /* stable refusal */ }
  throw new Refusal(code);
}

async function request() {
  let total = 0;
  const chunks = [];
  for await (const chunk of process.stdin) {
    total += chunk.length;
    check(total <= LIMIT, "request-limit");
    chunks.push(chunk);
  }
  const bytes = Buffer.concat(chunks);
  const input = parse(bytes, "request-invalid", true);
  check(Array.isArray(input) && input.length === 2 && validId(input[0]) &&
    Array.isArray(input[1]) && input[1].length > 0 && input[1].length <= 256, "request-invalid");
  return { id: input[0], rows: input[1], hash: digest(bytes) };
}

function keys(obj, list) {
  check(obj && Object.keys(obj).join(" ") === list &&
    Object.keys(obj).length === list.split(" ").length);
}

function snapshot(path) {
  check(lstatSync(path).isDirectory());
  check(JSON.stringify(readdirSync(path).sort()) === JSON.stringify(inventory));
  const bytes = read(join(path, MANIFEST), LIMIT);
  const doc = parse(bytes, "package-invalid");
  keys(doc, "schema module graph_revision capabilities artifacts scalar_abi");
  check(doc.schema === "semaprax.web.v4" && typeof doc.module === "string" && doc.module &&
    typeof doc.graph_revision === "string" && /^sha256:[0-9a-f]{64}$/.test(doc.graph_revision) &&
    Array.isArray(doc.capabilities) && !doc.capabilities.length &&
    Array.isArray(doc.artifacts) && doc.artifacts.length === FILES.length);
  let wasm;
  for (const [i, name] of FILES.entries()) {
    const item = doc.artifacts[i];
    keys(item, "path sha256");
    check(item.path === name && typeof item.sha256 === "string");
    const file = read(join(path, name), 1 << 20);
    check(digest(file) === "sha256:" + item.sha256, "artifact-mismatch");
    if (name === "app.wasm") wasm = file;
  }
  const abi = doc.scalar_abi;
  keys(abi, "schema functions");
  const entries = abi.functions;
  check(abi.schema === "semaprax.wasm-scalar.v1" && Array.isArray(entries) &&
    entries.length > 0 && entries.length <= 32);
  let previous = "";
  for (const item of entries) {
    keys(item, "stable_id wasm_export parameters result");
    const id = item.stable_id;
    check(validId(id) && previous < id && item.wasm_export === "spx_scalar_" +
      Buffer.from(id).toString("hex") && Array.isArray(item.parameters) &&
      [...item.parameters, item.result].every(t =>
        ["i64", "bool", "i32", "u8", "char", "f32", "f64"].includes(t)));
    previous = id;
  }
  return { hash: digest(bytes), entries, wasm };
}

function smallInteger(type, value) {
  check(Number.isInteger(value) && !Object.is(value, -0), "argument-invalid");
  const valid = type === "i32" ? value >= -2147483648 && value <= 2147483647 :
    type === "u8" ? value >= 0 && value <= 255 :
    type === "char" && value >= 0 && value <= 0x10ffff && !(value >= 0xd800 && value <= 0xdfff);
  check(valid, "argument-invalid");
  return value;
}

// Use big-endian IEEE words. Wasm and JS need not preserve NaN payloads.
function floatWord(type, value) {
  const narrow = type === "f32";
  check(typeof value === "number");
  if (Number.isNaN(value)) return narrow ? "7fc00000" : "7ff8000000000000";
  const bytes = Buffer.alloc(narrow ? 4 : 8);
  if (narrow) {
    check(Object.is(Math.fround(value), value));
    bytes.writeFloatBE(value);
  } else bytes.writeDoubleBE(value);
  return bytes.toString("hex");
}

function argument(type, value) {
  if (type === "bool") {
    check(typeof value === "boolean", "argument-invalid");
    return value;
  }
  if (type === "f32" || type === "f64") {
    check(typeof value === "string" && value.length === (type === "f32" ? 8 : 16) &&
      /^[0-9a-f]+$/.test(value), "argument-invalid");
    const bytes = Buffer.from(value, "hex");
    const number = type === "f32" ? bytes.readFloatBE() : bytes.readDoubleBE();
    check(floatWord(type, number) === value, "argument-invalid");
    return number;
  }
  if (type !== "i64") return smallInteger(type, value);
  check(typeof value === "string" && value.length <= 20 &&
    /^(0|-?[1-9][0-9]*)$/.test(value), "argument-invalid");
  const n = BigInt(value);
  check(BigInt.asIntN(64, n) === n, "argument-invalid");
  return n;
}

function result(type, value) {
  if (type === "i64") {
    check(typeof value === "bigint" && BigInt.asIntN(64, value) === value);
    return value.toString();
  }
  if (type === "f32" || type === "f64") return floatWord(type, value);
  return argument(type, value);
}

async function run({ path, budget, verify }) {
  const { id, rows, hash } = await request();
  const pkg = snapshot(path);
  const api = pkg.entries.find(entry => entry.stable_id === id);
  check(api, "unknown-export");
  const calls = rows.map(row => {
    check(Array.isArray(row) && row.length === api.parameters.length, "arity-invalid");
    return row.map((value, i) => argument(api.parameters[i], value));
  });
  const expected = verify && read(verify, LIMIT);
  if (expected) {
    const prior = parse(expected, "replay-mismatch");
    check(prior?.package === pkg.hash && prior.request === hash, "replay-mismatch");
  }

  // This is caller-selected trusted JS. Only the fixed binding is imported.
  let failed = false, results;
  try {
    const bindings = await import(pathToFileURL(join(path, "semaprax.bindings.js")));
    check(JSON.stringify(bindings.exportIds) === JSON.stringify(pkg.entries.map(e => e.stable_id)));
    const runtime = await bindings.instantiateBytes(pkg.wasm);
    results = calls.map(args => {
      const res = runtime.call(id, ...args);
      if (res.ok === true) return result(api.result, res.value);
      const s = res.status;
      check(res.ok === false && s.schema === "semaprax.status.v1" &&
        typeof s.domain_id === "string" && Number.isSafeInteger(s.code));
      failed = true;
      return [s.domain_id, s.code];
    });
  } catch {
    throw new Refusal("binding-refused");
  }
  const output = wire({ schema: "semaprax.scalar-batch.v1", request: hash, package: pkg.hash, results });
  check(output.length <= budget, "budget-exceeded");
  check(!expected || expected.equals(output), "replay-mismatch");
  check(snapshot(path).hash === pkg.hash, "file-drift");
  process.stdout.write(output);
  return failed ? 1 : 0;
}

if (process.argv.length === 3 && process.argv[2] === "--help") {
  console.log(USAGE);
} else {
  try {
    process.exitCode = await run(options(process.argv.slice(2)));
  } catch (error) {
    console.error(error instanceof Refusal ? error.message : "read-failed");
    process.exitCode = 2;
  }
}
