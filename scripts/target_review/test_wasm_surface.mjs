import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { isAbsolute, join } from "node:path";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";

const dir = mkdtempSync(join(tmpdir(), "wasm-surface-"));
after(() => rmSync(dir, { recursive: true, force: true }));
const tool = fileURLToPath(new URL("./wasm_surface.mjs", import.meta.url));
const sha = bytes => "sha256:" + createHash("sha256").update(bytes).digest("hex");
function file(name, bytes) {
  const path = join(dir, name);
  writeFileSync(path, bytes);
  return path;
}
function cli(expected, ...args) {
  const result = spawnSync(process.execPath, [tool, ...args], { cwd: dir, timeout: 10000 });
  assert.ifError(result.error);
  assert.equal(result.status, expected, result.stderr.toString());
  if (expected === 2) {
    assert.equal(result.stdout.length, 0);
    return result.stderr.toString().trimEnd();
  }
  assert.equal(result.stderr.length, 0);
  assert.equal(result.stdout.at(-1), 10);
  return { bytes: result.stdout, doc: JSON.parse(result.stdout) };
}

// Build tiny independent binary examples. Require that hostile-but-legal
// fixtures survive engine validation before testing review policy.
function leb(n) { return n < 128 ? [n] : [128 | (n & 127), ...leb(n >>> 7)]; }
const size = a => [...leb(a.length), ...a];
const text = s => size([...Buffer.from(s)]);
const section = (id, ...fields) => [id, ...size(fields.flat())];
const vec = (...items) => [...leb(items.length), ...items.flat()];
const core = (...parts) => Buffer.from([0, 97, 115, 109, 1, 0, 0, 0, ...parts.flat()]);
function artifact(name, ...parts) {
  const bytes = core(...parts);
  assert.equal(WebAssembly.validate(bytes), true, name);
  return file(name, bytes);
}
const empty = artifact("empty");
const fn = (...params) => [0x60, ...vec(...params), 0];
const imp = (mod, name, ...descriptor) => [...text(mod), ...text(name), ...descriptor];
const exp = (name, kind, id) => [...text(name), kind, id];

test("trapping automatic start is never executed, export _start is separate", () => {
  function build(name, automatic) {
    return artifact(name,
      section(1, vec(fn())), section(3, vec([0])),
      section(7, vec(exp("_start", 0, 0))),
      ...(automatic ? [section(8, 0)] : []),
      section(10, vec(size([0, 0, 11]))));
  }
  const a = build("manual", false), b = build("auto", true);
  assert.equal(cli(0, "--no-start", a).doc.current.surface.start, null);
  const { doc } = cli(1, "--no-start", "--baseline", a, b);
  assert.deepEqual(doc.current.surface.start, { index: 0, from: null });
  assert.deepEqual(doc.changes, ["start"]);
  assert.deepEqual(doc.denied, ["start"]);
});

test("resolves distinct import spaces, duplicate names and re-exported functions", () => {
  const make = (name, index) => artifact(name, section(1, vec(fn(127), fn(126))),
    section(2, vec(imp("m", "memory", 2, 1, 1, 5), imp("m", "f", 0, 0),
      imp("m", "flag", 3, 127, 0), imp("m", "f", 0, 1))),
    section(3, vec([0])),
    section(7, vec(exp("value", 0, index), exp("mem", 2, 0), exp("flag", 3, 0))),
    section(10, vec(size([0, 11]))));
  const a = make("one", 0), b = make("two", 1), c = make("local", 2);
  const { doc } = cli(1, "--baseline", a, b);
  const s = doc.current.surface;
  assert.deepEqual(doc.changes, ["exports"]);
  assert.deepEqual(s.imports.map(i => i.name), ["memory", "f", "flag", "f"]);
  assert.deepEqual(s.exports.map(e => e.from), [2, 0, 3]);
  assert.deepEqual(s.exports[2].type, { params: ["i64"], results: [] });
  assert.deepEqual(s.memories[0].type, { min: 1, max: 5 });
  assert.deepEqual(s.globals[0].type, { value: "i32", mutable: false });
  assert.deepEqual(cli(1, "--baseline", a, c).doc.changes, ["exports"]);
});

test("same export name and imported slot with different wire result", () => {
  const make = (name, result) => artifact(name,
    section(1, vec([0x60, 0, 2, 127, result])),
    section(2, vec(imp("host", "read", 0, 0))),
    section(7, vec(exp("read", 0, 0))));
  const { doc } = cli(1, "--baseline", make("f32", 125), make("f64", 124));
  assert.deepEqual(doc.changes, ["imports", "exports"]);
  assert.deepEqual(doc.current.surface.exports[0].type.results, ["i32", "f64"]);
});

test("bom-bearing imports retain their actual names and never supply authority", () => {
  const make = (name, mod) => artifact(name, section(1, vec(fn())),
    section(2, vec(imp(mod, "__proto__", 0, 0))), section(8, 0));
  const a = make("plain", "env"), b = make("bom", "\ufeffenv");
  const { doc } = cli(1, "--no-imports", "--no-start", "--baseline", a, b);
  assert.deepEqual(doc.changes, ["imports"]);
  assert.deepEqual(doc.denied, ["imports", "start"]);
  assert.equal(doc.current.surface.imports[0].module, "\ufeffenv");
  assert.deepEqual(doc.current.surface.start, { index: 0, from: 0 });
  assert.equal(cli(1, "--no-imports", "--baseline", a, a).doc.status, "identical");
});

test("memory ceilings, table limits and global mutability are independently visible", () => {
  const make = (name, limit, mutable, min) => artifact(name,
    section(4, vec([112, 0, min])), section(5, vec([1, 0, limit])),
    section(6, vec([126, mutable, 0x42, 0x80, 1, 11], [125, 0, 0x43, 0, 0, 0, 0, 11])));
  const a = make("initial", 5, 0, 0);
  for (const [area, args] of [
    ["tables", [5, 0, 2]], ["memories", [6, 0, 0]], ["globals", [5, 1, 0]],
  ]) {
    assert.deepEqual(cli(1, "--baseline", a, make(area, ...args)).doc.changes, [area]);
  }
});

test("content identity is separate from compatibility and replay binds exact bytes", () => {
  const a = artifact("v1", section(0, text("v1")));
  const b = artifact("v2", section(0, text("v2")));
  const args = ["--baseline", a, b];
  const { bytes, doc } = cli(0, ...args);
  assert.equal(doc.status, "bytes-only");
  assert.deepEqual(doc.changes, []);
  assert.equal(doc.current.digest, sha(readFileSync(b)));
  assert.equal(doc.prior.digest, sha(readFileSync(a)));
  const proof = file("report", bytes);
  assert.deepEqual(cli(0, "--verify", proof, ...args).bytes, bytes);
  assert.equal(cli(2, "--verify", proof, "--baseline", b, a), "replay-mismatch");
  assert.equal(cli(2, "--verify", file("trailing", bytes.toString() + "\n"), ...args), "replay-mismatch");
});

test("compact refusal binds full report with exact LF-inclusive limit", () => {
  const args = ["--baseline", empty, artifact("added", section(5, vec([0, 1])))];
  const full = cli(1, ...args), small = cli(1, "--compact", ...args);
  assert.deepEqual(small.doc.changes, ["memories"]);
  assert.equal(small.doc.report, sha(full.bytes));
  const report = file("brief", small.bytes);
  const match = ["--verify", report, "--compact", "--max-bytes", String(small.bytes.length)];
  assert.deepEqual(cli(1, ...match, ...args).bytes, small.bytes);
  assert.equal(cli(2, "--compact", "--max-bytes", String(small.bytes.length - 1), ...args), "budget-exceeded");
  assert.equal(cli(2, "--verify", report, ...args), "replay-mismatch");
});

test("invalid code and unsupported or oversized interfaces cannot produce an inventory", () => {
  const malformed = core(section(1, vec(fn())), section(3, vec([0])),
    section(10, vec(size([0, 0x41, 0, 11])))); // extra value on stack
  assert.equal(cli(2, file("wrongBody", malformed)), "invalid-wasm");
  assert.equal(cli(2, file("badIndex", core(section(7, vec(exp("x", 0, 0)))))), "invalid-wasm");
  assert.equal(cli(2, artifact("simd", section(1, vec(fn(123))))), "unsupported-wasm");
  assert.equal(cli(2, artifact("shared", section(5, vec([3, 0, 1])))), "unsupported-wasm");
  assert.equal(cli(2, artifact("long", section(1, vec(fn())),
    section(2, vec(imp("m", "x".repeat(1025), 0, 0))))), "surface-limit");
  assert.equal(cli(2, file("big", Buffer.alloc(1048577))), "file-limit");
});

test("missing files, symlinks, directories and ambiguous options fail without output", () => {
  const link = join(dir, "link");
  symlinkSync(empty, link);
  assert.equal(cli(2, link), "read-failed");
  assert.equal(cli(2, dir), "file-required");
  assert.equal(cli(2, "--verify", join(dir, "missing"), empty), "read-failed");
  for (const args of [
    ["--baseline"], ["--no-imports", "--no-imports"], ["--unknown"],
    [empty], ["--max-bytes", "1e3"], ["--compact", "--max-bytes", "4097"],
  ]) assert.equal(cli(2, ...args, empty), "usage");
});

test("real scalar export builds expose actual host imports and a stable adapter signature", () => {
  assert.ok(isAbsolute(process.env.SPX), "Set SPX to a trusted absolute compiler path");
  function build(name, ids) {
    const out = join(dir, name);
    const source = fileURLToPath(new URL("../../examples/calculator.spx", import.meta.url));
    const r = spawnSync(process.env.SPX, ["build", source, "--target", "web",
      ...ids.flatMap(id => ["--export", id]), "-o", out], { cwd: dir, timeout: 30000 });
    assert.ifError(r.error);
    assert.equal(r.status, 0, r.stderr.toString());
    return join(out, "app.wasm");
  }
  const add = build("first", ["calculator.add"]);
  const both = build("second", ["calculator.add", "calculator.multiply"]);
  const { doc } = cli(1, "--baseline", add, both);
  assert.deepEqual(doc.changes, ["exports"]);
  const s = doc.prior.surface;
  assert.deepEqual(s.exports, [{
    name: "spx_scalar_" + Buffer.from("calculator.add").toString("hex"),
    kind: "function", type: { params: ["i64", "i64"], results: ["i64"] }, from: null,
  }]);
  assert.ok(s.imports.some(row => row.module === "env" && row.name === "spx_add"));
  assert.deepEqual(cli(1, "--no-imports", "--no-start", add).doc.denied, ["imports"]);
});

test("export order is incidental, whereas reordered import slots change the interface", () => {
  const x = imp("x", "run", 0, 0), y = imp("y", "run", 0, 0);
  const a = exp("a", 0, 0), b = exp("b", 0, 1);
  function ordered(name, imports, exports) {
    return artifact(name, section(1, vec(fn())), section(2, vec(...imports)),
      section(7, vec(...exports)));
  }
  const base = ordered("base", [x, y], [a, b]);
  const reordered = ordered("reordered", [x, y], [b, a]);
  const retargeted = ordered("retargeted", [y, x], [a, b]);
  assert.equal(cli(0, "--baseline", base, reordered).doc.status, "bytes-only");
  assert.deepEqual(cli(1, "--baseline", base, retargeted).doc.changes, ["imports"]);
});

test("bounded summary cannot hide a full receipt over the byte ceiling", () => {
  const header = core(section(1, vec(fn())), section(2, vec(imp("m", "f", 0, 0))));
  // Valid UTF-8 NULs expand to six bytes each in the canonical JSON.
  const entries = Array.from({ length: 190 }, (_, i) => exp("\0".repeat(995) + i, 0, 0));
  const module = Buffer.concat([header, Buffer.from(section(7, vec(...entries)))]);
  assert.equal(WebAssembly.validate(module), true);
  const path = file("amplified", module);
  assert.equal(cli(2, path), "report-limit");
  assert.equal(cli(2, "--compact", path), "report-limit");
});
