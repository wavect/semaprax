// Trusted local package only. The request never names a file, module or export.
import { createHash } from "node:crypto";
import { lstatSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const methods = new Map([
  ["count", ["unicode.count", 0]],
  ["utf16_count", ["unicode.utf16_count", 0]],
  ["utf16_offset", ["unicode.web.utf16_offset", 1]],
  ["byte_from_utf16", ["unicode.web.byte_from_utf16", 1]],
  ["width", ["unicode.width", 0]],
  ["byte", ["unicode.web.byte_at", 1]],
  ["offset", ["unicode.web.byte_offset", 1]],
  ["scalar_at", ["unicode.web.scalar_at", 1]],
  ["scalar_width", ["unicode.web.scalar_width", 1]],
  ["scalar_byte", ["unicode.web.scalar_byte", 2]],
  ["scalar_offset", ["unicode.web.scalar_offset", 1]],
  ["find", ["unicode.web.find", 2]],
  ["find_text", ["unicode.web.find_text", 2]],
]);
const ids = [...methods.values()].map(([id]) => id).sort();
const hash = data => createHash("sha256").update(data).digest("hex");

class Refusal extends Error {}
function check(ok, reason = "invalid-question") {
  if (!ok) throw new Refusal(reason);
}

function word(n) {
  check(Number.isSafeInteger(n) && n >= 0 && n <= 0xffffffff);
  const bytes = new Uint8Array(4);
  new DataView(bytes.buffer).setUint32(0, n, true);
  return bytes;
}

function prepare(item) {
  const name = Array.isArray(item) ? item[0] : item;
  const entry = methods.get(name);
  check(entry);
  const [id, arity] = entry;
  if (!arity) {
    check(item === name);
    return [id];
  }
  check(Array.isArray(item) && item.length === arity + 1);
  if (name === "find_text") {
    const needle = item[2];
    check(typeof needle === "string" && needle.isWellFormed());
    const encoded = new TextEncoder().encode(needle);
    check(encoded.length <= 256, "work-limit");
    return [id, word(item[1]), encoded];
  }
  if (name === "find" || name === "scalar_width" || name === "scalar_byte") {
    const point = item[name === "find" ? 2 : 1];
    check(Number.isInteger(point) && point <= 0x10ffff && !(point >= 0xd800 && point <= 0xdfff));
  }
  return [id, ...item.slice(1).map(word)];
}

async function request() {
  const chunks = [];
  let size = 0;
  for await (const chunk of process.stdin) {
    size += chunk.length;
    check(size <= 32768, "request-limit");
    chunks.push(chunk);
  }
  const bytes = Buffer.concat(chunks);
  let frame;
  try {
    frame = JSON.parse(bytes.toString("utf8"));
    const canonical = Buffer.from(JSON.stringify(frame));
    if (!bytes.equals(canonical) && !bytes.equals(Buffer.concat([canonical, Buffer.of(10)]))) {
      throw new Error();
    }
  } catch {
    throw new Refusal("invalid-frame");
  }
  check(Array.isArray(frame) && frame.length === 2, "invalid-frame");
  const [text, items] = frame;
  check(typeof text === "string" && text.isWellFormed(), "invalid-text");
  check(Array.isArray(items) && items.length > 0 && items.length <= 128, "question-limit");
  const input = new TextEncoder().encode(text);
  const calls = items.map(prepare);
  const work = calls.reduce((sum, [id, , needle]) => sum + input.length *
    (id === "unicode.web.find_text" ? 1 + needle.length : 1), 0);
  check(input.length <= 4096 && work <= 32768, "work-limit");
  return { input, calls, digest: "sha256:" + hash(bytes) };
}

async function main() {
  check(process.argv.length === 3 && process.argv[2] && !process.argv[2].startsWith("-"), "usage");
  const dir = resolve(process.argv[2]);
  const { input, calls, digest } = await request();
  check(lstatSync(dir).isDirectory(), "invalid-package");
  for (const name of ["app.wasm", "semaprax.bindings.js", "semaprax.js",
    "semaprax.data-exports.json", "package.json"]) {
    const stat = lstatSync(join(dir, name));
    check(stat.isFile() && stat.size <= 1024 * 1024, "invalid-package");
  }
  const raw = new Uint8Array(readFileSync(join(dir, "app.wasm")));
  const wasm = hash(raw);
  const manifest = JSON.parse(readFileSync(join(dir, "semaprax.data-exports.json"), "utf8"));
  check(manifest.schema === "semaprax.data-exports.v1" && manifest.package === "unicode-cursor" &&
    manifest.wasm.path === "app.wasm" && manifest.wasm.sha256 === wasm &&
    JSON.stringify(manifest.functions.map(f => f.stable_id)) === JSON.stringify(ids), "invalid-package");
  const binding = await import(pathToFileURL(join(dir, "semaprax.bindings.js")));
  check(JSON.stringify(binding.exportIds) === JSON.stringify(ids), "invalid-package");
  const runtime = await binding.instantiate(raw);
  check(runtime.wasmSha256 === wasm, "invalid-package");
  const results = calls.map(([id, ...args]) => {
    const encode = id === "unicode.web.scalar_width" || id === "unicode.web.scalar_byte";
    const n = encode ? runtime.call(id, ...args) : runtime.call(id, input, ...args);
    check(typeof n === "bigint" && n >= -1n && n <= 0x10ffffn, "invalid-result");
    return Number(n);
  });
  process.stdout.write(JSON.stringify({ request: digest, wasm: "sha256:" + wasm, results }) + "\n");
}

try {
  await main();
} catch (error) {
  console.error(error instanceof Refusal ? error.message : "package-refused");
  process.exitCode = 2;
}
