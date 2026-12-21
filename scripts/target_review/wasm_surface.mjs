// Read-only review for already-built Core Wasm modules. Never link or instantiate.
import { createHash } from "node:crypto";
import { closeSync, constants, fstatSync, openSync, readSync } from "node:fs";

const LIMIT = 1 << 20;
const HELP = "node wasm_surface.mjs [--baseline FILE] [--no-imports] [--no-start] " +
  "[--compact] [--max-bytes N] [--verify REPORT] FILE";
const digest = bytes => "sha256:" + createHash("sha256").update(bytes).digest("hex");
const wire = obj => Buffer.from(JSON.stringify(obj) + "\n");

class Refusal extends Error {}
function requireThat(ok, code = "unsupported-wasm") {
  if (!ok) throw new Refusal(code);
}

function options(args) {
  const values = new Map();
  let file;
  for (let i = 0; i < args.length; i++) {
    const key = args[i];
    requireThat(!values.has(key), "usage");
    if (["--baseline", "--max-bytes", "--verify"].includes(key)) {
      const arg = args[++i];
      requireThat(arg && !arg.startsWith("-"), "usage");
      values.set(key, arg);
    } else if (["--compact", "--no-imports", "--no-start"].includes(key)) {
      values.set(key, true);
    } else {
      requireThat(!file && key && !key.startsWith("-"), "usage");
      file = key;
    }
  }
  const compact = values.has("--compact");
  const ceiling = compact ? 4096 : LIMIT;
  const max = values.get("--max-bytes") ?? String(ceiling);
  requireThat(file && /^[1-9][0-9]{0,6}$/.test(max) && Number(max) <= ceiling, "usage");
  return {
    file, compact, budget: Number(max),
    baseline: values.get("--baseline"), verify: values.get("--verify"),
    policy: { noImports: values.has("--no-imports"), noStart: values.has("--no-start") },
  };
}

function read(path) {
  const { O_RDONLY, O_NOFOLLOW, O_NONBLOCK } = constants;
  requireThat(O_NOFOLLOW && O_NONBLOCK, "unsupported-platform");
  const fd = openSync(path, O_RDONLY | O_NOFOLLOW | O_NONBLOCK);
  try {
    const stat = fstatSync(fd);
    requireThat(stat.isFile(), "file-required");
    requireThat(stat.size <= LIMIT, "file-limit");
    const buffer = Buffer.alloc(stat.size + 1);
    let at = 0;
    while (at < buffer.length) {
      const n = readSync(fd, buffer, at, buffer.length - at, null);
      if (n === 0) break;
      at += n;
    }
    requireThat(at === stat.size, "input-drift");
    return buffer.subarray(0, at);
  } finally {
    closeSync(fd);
  }
}

// Engine validation owns the binary grammar and instruction typing. This
// subset decoder owns bounds, feature admission and index-space resolution.
const utf8 = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
const TYPES = new Map([
  [0x7f, "i32"], [0x7e, "i64"], [0x7d, "f32"], [0x7c, "f64"],
  [0x70, "funcref"], [0x6f, "externref"],
]);
class Reader {
  constructor(bytes) {
    this.bytes = bytes;
    this.at = 0;
  }
  get done() { return this.at === this.bytes.length; }
  byte() {
    requireThat(!this.done);
    return this.bytes[this.at++];
  }
  take(size) {
    const begin = this.at;
    this.at += size;
    requireThat(this.at <= this.bytes.length);
    return this.bytes.subarray(begin, this.at);
  }
  u32() {
    let n = 0;
    for (let mul = 1; mul < 2 ** 32; mul *= 128) {
      const b = this.byte();
      n += (b & 127) * mul;
      if (b < 128 && n <= 0xffffffff) return n;
    }
    throw new Refusal("unsupported-wasm");
  }
  count(limit = 1024) {
    const n = this.u32();
    requireThat(n <= limit, "surface-limit");
    return n;
  }
  vector(parse, limit) {
    return Array.from({ length: this.count(limit) }, parse);
  }
  name() { return utf8.decode(this.take(this.count())); }
  type() {
    const t = TYPES.get(this.byte());
    requireThat(t);
    return t;
  }
  signature() {
    requireThat(this.byte() === 0x60);
    const lanes = () => this.vector(() => this.type(), 64);
    return { params: lanes(), results: lanes() };
  }
  limits() {
    const flags = this.byte();
    requireThat(flags <= 1); // ordinary unshared, 32-bit limits
    return { min: this.u32(), max: flags ? this.u32() : null };
  }
  table() {
    const element = this.type();
    requireThat(element === "funcref" || element === "externref");
    return { element, ...this.limits() };
  }
  global() {
    const value = this.type();
    const mutable = this.byte();
    requireThat(mutable <= 1);
    return { value, mutable: !!mutable };
  }
  initializer() {
    // One MVP numeric constant, global.get, ref.null or ref.func, then end.
    const op = this.byte();
    if ([0x41, 0x42, 0x23, 0xd0, 0xd2].includes(op)) {
      while (this.byte() & 128) { /* validated LEB operand */ }
    } else if (op === 0x43 || op === 0x44) {
      this.take(op === 0x43 ? 4 : 8);
    } else {
      throw new Refusal("unsupported-wasm");
    }
    requireThat(this.byte() === 0x0b);
  }
}

function inspect(bytes) {
  requireThat(WebAssembly.validate(bytes), "invalid-wasm");
  const r = new Reader(bytes);
  requireThat(r.take(8).toString("hex") === "0061736d01000000");
  const kinds = ["function", "table", "memory", "global"];
  const spaces = kinds.map(() => []);
  const imports = [];
  const exports = [];
  let types = [];
  let start = null;
  function declare(reader, kind, from = null) {
    let type;
    switch (kind) {
      case 0: type = types[reader.u32()]; break;
      case 1: type = reader.table(); break;
      case 2: type = reader.limits(); break;
      case 3: type = reader.global(); break;
    }
    requireThat(type);
    const item = { kind: kinds[kind], type, from };
    spaces[kind].push(item);
    return item;
  }
  while (!r.done) {
    const id = r.byte();
    const s = new Reader(r.take(r.u32()));
    if ([0, 9, 10, 11, 12].includes(id)) continue;
    if (id === 1) {
      types = s.vector(() => s.signature(), 4096);
    } else if (id === 2) {
      for (let i = 0, n = s.count(); i < n; i++) {
        const module = s.name(), name = s.name();
        const { kind, type } = declare(s, s.byte(), i);
        imports.push({ module, name, kind, type });
      }
    } else if (id >= 3 && id <= 6) {
      const kind = id - 3;
      for (let i = 0, n = s.count(kind === 0 ? 16384 : 1024); i < n; i++) {
        declare(s, kind);
        if (kind === 3) s.initializer();
      }
    } else if (id === 7) {
      for (let i = 0, n = s.count(); i < n; i++) {
        const name = s.name();
        const item = spaces[s.byte()]?.[s.u32()];
        requireThat(item);
        exports.push({ name, ...item });
      }
    } else if (id === 8) {
      const index = s.u32();
      const item = spaces[0][index];
      requireThat(item);
      start = { index, from: item.from };
    } else {
      throw new Refusal("unsupported-wasm");
    }
    requireThat(s.done);
  }
  // Export order carries no type information. Never reorder import slots.
  exports.sort((a, b) => a.name < b.name ? -1 : a.name === b.name ? 0 : 1);
  const surface = { imports, exports, tables: spaces[1], memories: spaces[2], globals: spaces[3], start };
  return { digest: digest(bytes), bytes: bytes.length, surface };
}

function review({ file, baseline, policy, verify, compact, budget }) {
  const inputs = new Map();
  function snapshot(path) {
    if (!inputs.has(path)) inputs.set(path, read(path));
    return inputs.get(path);
  }
  const prior = baseline ? inspect(snapshot(baseline)) : null;
  const current = inspect(snapshot(file));
  const { surface } = current;
  const changes = prior ? Object.keys(surface).filter(
    key => JSON.stringify(prior.surface[key]) !== JSON.stringify(surface[key]),
  ) : [];
  const denied = [];
  if (policy.noImports && surface.imports.length) denied.push("imports");
  if (policy.noStart && surface.start) denied.push("start");
  const status = prior === null ? "inventory" : prior.digest === current.digest ? "identical" :
    changes.length ? "drift" : "bytes-only";
  const ok = !changes.length && !denied.length;
  const decision = { ok, status, changes, policy, denied };
  const full = wire({ schema: "semaprax.wasm-surface.v1", ...decision, prior, current });
  requireThat(full.length <= LIMIT, "report-limit");
  const output = compact ? wire({
    schema: "semaprax.wasm-surface-summary.v1", report: digest(full), ...decision,
    imports: surface.imports.length, exports: surface.exports.length,
    tables: surface.tables.length, memories: surface.memories.length,
    globals: surface.globals.length, start: surface.start !== null,
  }) : full;
  requireThat(output.length <= budget, "budget-exceeded");
  if (verify) requireThat(output.equals(snapshot(verify)), "replay-mismatch");
  for (const [path, original] of inputs) {
    requireThat(original.equals(read(path)), "input-drift");
  }
  process.stdout.write(output);
  return ok ? 0 : 1;
}

if (process.argv.length === 3 && process.argv[2] === "--help") {
  console.log(HELP);
} else {
  try {
    process.exitCode = review(options(process.argv.slice(2)));
  } catch (error) {
    console.error(error instanceof Refusal ? error.message : "read-failed");
    process.exitCode = 2;
  }
}
