// Shared by server and browser: checked i64 arithmetic, string helpers, codec, validation.
export class Trap extends Error {
  constructor(code) { super(code); this.name = "Trap"; this.code = code; }
}
// Return false only when creation is definitely unavailable to this principal.
// Row policies use their compiler-derived partial predicate; unknown inputs
// and preview failures leave admission to the authoritative concrete check.
export function canNew(c, target) {
  const ent = target?.ent ?? target;
  const policy = ent?.canWrite;
  if (c.free || !policy) return true;
  if (!policy.row) {
    try { return policy.test({}, c.u) === true; } catch { return false; }
  }
  if (typeof policy.create !== "function") return true;
  try { return policy.create(c.u) !== false; } catch { return true; }
}
const MIN = -(2n ** 63n), MAX = 2n ** 63n - 1n;
const chk = (v) => { if (v < MIN || v > MAX) throw new Trap("overflow"); return v; };
const nz = (b) => { if (b === 0n) throw new Trap("division_by_zero"); return b; };
export const add = (a, b) => chk(a + b);
export const sub = (a, b) => chk(a - b);
export const mul = (a, b) => chk(a * b);
export const div = (a, b) => chk(a / nz(b));
export const rem = (a, b) => { nz(b); if (a === MIN && b === -1n) throw new Trap("overflow"); return a % b; };
export const neg = (a) => chk(-a);
// Count exactly in Number on the supported engines, then convert once.
// Even three bytes per UTF-16 unit is below their safe integer limit.
const nonASCII = /[^\x00-\x7f]/, highSurrogate = /[\ud800-\udbff]/;
export function len(s) {
  if (!nonASCII.test(s)) return BigInt(s.length);
  let bytes = s.length;
  for (let i = 0; i < s.length; i++) {
    const cp = s.codePointAt(i);
    if (cp < 0x80) continue;
    // A pair costs four bytes for two units. An unpaired surrogate
    // becomes U+FFFD and costs three bytes for one, like TextEncoder.
    bytes += cp < 0x800 ? 1 : 2;
    if (cp > 0xffff) i++;
  }
  return BigInt(bytes);
}
export function lenChars(s) {
  if (!highSurrogate.test(s)) return BigInt(s.length);
  let count = s.length;
  for (let i = 0; i < s.length; i++) {
    if (s.codePointAt(i) > 0xffff) { count--; i++; }
  }
  return BigInt(count);
}
export const isEmpty = (s) => s.length === 0;
export const contains = (s, t) => s.includes(t);
export const startsWith = (s, t) => s.startsWith(t);
export const concat = (a, b) => a + b;
export const fromI64 = (n) => n.toString();
export const unreachable = () => { throw new Trap("unreachable"); };
export const precondition = (ok) => { if (!ok) throw new Trap("precondition"); return true; };

export const postcondition = (ok) => { if (!ok) throw new Trap("postcondition"); return true; };

// ---- codec ----
class Raw { constructor(source) { this.source = source; } }
// JSON numeric tokens stay distinguishable from form controls, whose values
// are decimal strings decoded by the browser before it serializes a request.
export const isJSONNumber = (value) => value instanceof Raw || typeof value === "number";
// Older WebViews don't expose the original number to a JSON reviver.
// Validate first, so rewriting a token can never make bad JSON acceptable.
// Tag every string value as well as every number. Keys stay unchanged, even
// when escaped or repeated. The second parse handles escapes and nesting.
const sourceTokens = JSON.parse("0", (_, value, ctx) => ctx?.source) === "0";
function parseWithTags(text) {
  JSON.parse(text);
  const tagged = text.replace(/"(?:[^"\\]|\\.)*"(\s*:)?|-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?/g,
    (token, key) => key ? token : token[0] === '"' ? '"s' + token.slice(1) : '"n' + token + '"');
  return JSON.parse(tagged, (_, v) => typeof v !== "string" ? v
    : v[0] === "n" ? new Raw(v.slice(1)) : v.slice(1));
}
export const parseJSON = sourceTokens
  ? text => JSON.parse(text, (_, v, ctx) => typeof v === "number" ? new Raw(ctx.source) : v)
  : parseWithTags;

const BAD_SURROGATE = /[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]/;
const INT_ERR = "must be an integer within the signed 64-bit range";
function toInt(v) {
  if (typeof v === "number") return Number.isSafeInteger(v) ? BigInt(v) : null;
  const wire = v instanceof Raw;
  const s = wire ? v.source : v;
  if (typeof s !== "string" || (!wire && !/^-?\d+$/.test(s))) return null;
  // JSON.parse already checked the token grammar. Move the decimal point
  // exactly, never rounding a fractional proposal through binary64.
  const negative = s.startsWith("-");
  const exp = s.search(/[eE]/);
  const mantissa = s.slice(negative ? 1 : 0, exp < 0 ? s.length : exp);
  const dot = mantissa.indexOf(".");
  const digits = mantissa.replace(".", "").replace(/^0+/, "");
  if (!digits) return 0n;
  const exponent = exp < 0 ? 0 : Number(s.slice(exp + 1));
  if (!Number.isSafeInteger(exponent)) return null;
  const length = digits.length + exponent - (dot < 0 ? 0 : mantissa.length - dot - 1);
  // Only zeroes may be discarded, and no exponent can force allocation
  // of more than 19 digits for conversion, even for an oversized token.
  if (length < 1 || length > 19 || /[1-9]/.test(digits.slice(length))) return null;
  const magnitude = BigInt(digits.slice(0, length).padEnd(length, "0"));
  const n = negative ? -magnitude : magnitude;
  return n >= MIN && n <= MAX ? n : null;
}
function toFloat(v) {
  let n = null;
  if (v instanceof Raw) n = Number(v.source);
  else if (typeof v === "number") n = v;
  else if (typeof v === "string" && /^-?\d+(\.\d+)?([eE][+-]?\d+)?$/.test(v)) n = Number(v);
  return Number.isFinite(n) ? n : null;
}
// ---- uploads ----
// A nominal value, never a string, path or grant. `name` is client data.
// Only the server and a newly chosen browser file hold `bytes`.
export class Upload {
  constructor(name, size, sha256, bytes = null) {
    Object.assign(this, { name, size, sha256, bytes });
    Object.freeze(this);
  }
}
export const uploadName = (s) => typeof s === "string" && s !== "" && !/[\x00-\x1f"\x7f-\x9f]/.test(s) &&
  !BAD_SURROGATE.test(s) && len(s) <= 255n;
export const uploadText = (v) => `${v.name} (${v.size} bytes, sha256 ${v.sha256})`;
export const sameValue = (a, b) => a === b || (a instanceof Upload && b instanceof Upload &&
  a.name === b.name && a.size === b.size && a.sha256 === b.sha256);
export function uploadView(v) {
  if (!v?.bytes) throw new Trap("upload_unavailable");
  return v.bytes;
}
export const byteLen = (view) => BigInt(view.length);
export const byteAt = (view, i) => i < BigInt(view.length) ? view[Number(i)] : undefined;
// Uploads are immutable. Encode each one once, not on every later save.
const encoded = new WeakMap();
function uploadData(v) {
  let data = encoded.get(v);
  if (data === undefined) {
    const bytes = uploadView(v), parts = [];
    for (let i = 0; i < bytes.length; i += 8192) parts.push(String.fromCharCode(...bytes.subarray(i, i + 8192)));
    data = btoa(parts.join(""));
    encoded.set(v, data);
  }
  return data;
}
function decodeUpload(f, v) {
  if (v instanceof Upload) return v.size <= Number(f.max) ? v : null;
  if (v === null || typeof v !== "object" || Array.isArray(v) || v instanceof Raw) return null;
  const stored = Object.hasOwn(v, "data"), size = toInt(v.size);
  if (Object.keys(v).length !== (stored ? 4 : 3) || !uploadName(v.name) || size === null || size < 0n ||
      size > BigInt(f.max) || typeof v.sha256 !== "string" || !/^[0-9a-f]{64}$/.test(v.sha256)) return null;
  if (!stored) return new Upload(v.name, Number(size), v.sha256);
  let bytes;
  try { bytes = Uint8Array.from(atob(v.data), (c) => c.charCodeAt(0)); } catch { return null; }
  const upload = new Upload(v.name, Number(size), v.sha256, bytes);
  return BigInt(bytes.length) === size && uploadData(upload) === v.data ? upload : null;
}
// -> [value] on success, [undefined, message] on failure.
export function decodeValue(f, enums, v) {
  const bad = (m) => [undefined, m];
  switch (f.type) {
    case "int": case "ref": { const n = toInt(v); return n === null ? bad(INT_ERR) : [n]; }
    case "float": { const n = toFloat(v); return n === null ? bad("must be a finite number") : [n]; }
    case "bool": return typeof v === "boolean" ? [v] : bad("must be true or false");
    case "string": return typeof v === "string" && !BAD_SURROGATE.test(v) ? [v] : bad("must be a string");
    case "char": return typeof v === "string" && !BAD_SURROGATE.test(v) && [...v].length === 1 ? [v] : bad("must be exactly one Unicode character");
    case "enum": { const cases = enums[f.enum] || []; return cases.includes(v) ? [v] : bad("must be one of " + cases.join(", ")); }
    case "upload": { const u = decodeUpload(f, v); return u ? [u] : bad(`must be a file of at most ${f.max} bytes`); }
  }
  return bad("unsupported field type " + f.type);
}
// Decode a parsed JSON object into the in-memory row. Returns {row, errors, bad} where bad is the set of failed fields.
export function decodeRow(ent, enums, input, withId = false) {
  const row = Object.create(null), errors = [], bad = new Set();
  for (const f of ent.fields) {
    if (!Object.hasOwn(input, f.name) || input[f.name] === null) { errors.push({ field: f.name, message: "is required" }); bad.add(f.name); continue; }
    const [v, m] = decodeValue(f, enums, input[f.name]);
    if (m) { errors.push({ field: f.name, message: m }); bad.add(f.name); } else row[f.name] = v;
  }
  if (withId && Object.hasOwn(input, "id")) { const id = toInt(input.id); if (id !== null) row.id = id; }
  return { row, errors, bad };
}
export const encValue = (f, v, strInts) => {
  switch (f.type) {
    case "int": case "ref": return strInts ? JSON.stringify(v.toString()) : v.toString();
    case "float": return String(v);
    case "bool": return v ? "true" : "false";
    // Only storage text carries the contents. Responses carry the descriptor.
    case "upload": return JSON.stringify({ name: v.name, size: v.size, sha256: v.sha256, ...(strInts && { data: uploadData(v) }) });
    default: return JSON.stringify(v);
  }
};
// The sort key and the wire column must select the same failure.
export function computedValue(column, row) {
  try {
    const value = column.value(row);
    return column.type === "float" && !Number.isFinite(value) ? { error: "non_finite" } : value;
  } catch (e) { return { error: e instanceof Trap ? e.code : "error" }; }
}
export function evalComputed(ent, row) {
  const out = Object.create(null);
  for (const column of ent.computed || []) out[column.name] = computedValue(column, row);
  return out;
}
// Encode a row as JSON text. ints are written from BigInt digits (exact). opts: {computed, strInts}.
export function toJSON(ent, row, opts = {}) {
  const parts = [];
  if (row.id !== undefined) parts.push('"id":' + encValue({ type: "int" }, row.id, opts.strInts));
  for (const f of ent.fields) parts.push(JSON.stringify(f.name) + ":" + encValue(f, row[f.name], opts.strInts));
  if (opts.computed) {
    const cv = evalComputed(ent, row);
    for (const c of ent.computed || []) {
      const v = cv[c.name];
      parts.push(JSON.stringify(c.name) + ":" + (v !== null && typeof v === "object" ? '{"error":' + JSON.stringify(v.error) + "}" : encValue(c, v)));
    }
  }
  return "{" + parts.join(",") + "}";
}
// Bind the stored row, including its exact integer id, to this entity.
// Computed values (including rollups), passwords and UI state stay out.
export const rowMatchInput = (ent, row) => ent.path + "\n" + toJSON(ent, row);

// Failed rules as [{field, message: rule text}]; a rule fails when its test returns false or throws.
// Rules touching a field in `bad` (undecodable) are skipped.
export function evalRules(ent, row, bad = new Set()) {
  const out = [];
  for (const r of ent.rules || []) {
    // A browser has only the descriptor of a stored upload. The server has
    // the contents and always evaluates these rules.
    if ((r.fields || []).some((f) => bad.has(f) || (row[f] instanceof Upload && !row[f].bytes))) continue;
    let ok;
    try { ok = r.test(row) === true; } catch { ok = false; }
    if (!ok) out.push({ field: (r.fields && r.fields[0]) || "", message: r.text });
  }
  return out;
}
// Synthesize one row satisfying every rule of `ent` (refs: {targetPath: id}). -> {row} | {fail: rule text}.
// Depth-first over per-field candidates, rules checked as soon as their fields are chosen; `budget` caps rule evaluations.
// opt: {fixed: {field: value}, extra: [{text, test}] (checked once the row is complete), vary: more string candidates}.
// Workflow fields only take the first case of their enum.
export function synthesizeRow(ent, enums, refs, budget = 20000, opt = {}) {
  const fs = ent.fields, idx = new Map(fs.map((f, i) => [f.name, i]));
  const steps = new Set((ent.steps || []).map((s) => s.field)), fixed = opt.fixed || {};
  const lits = [];
  for (const r of ent.rules || []) for (const m of r.text.matchAll(/"((?:[^"\\]|\\.)*)"/g)) {
    let s; try { s = JSON.parse(m[0]); } catch { s = m[1]; }
    if (s !== "" && !lits.includes(s)) lits.push(s);
  }
  const more = opt.vary ? [1, 2, 3, 4, 5, 6, 7, 8, 9].flatMap((i) => [...lits.flatMap((l) => [l + "abcd" + i, "abcd" + i + l + "x.io"]), "abcd" + i]) : [];
  const locked = new Map((ent.defaults || []).filter(d => d.locked).map(d => [d.name, d.value]));
  const cand = (f) => {
    if (locked.has(f.name)) return [locked.get(f.name)];
    if (Object.hasOwn(fixed, f.name)) return [fixed[f.name]];
    switch (f.type) {
      case "string": return [...new Set(["", ...lits.flatMap((l) => [l + "abcd", "abcd" + l + "x.io"]), "ab", "abc", "abcd", "abcdefgh", ...more])];
      case "int": return [0, 1, 2, 3, 5, 10, 24, 50, 100, 1000].map(BigInt);
      case "float": return [0, 1.5, 100.5];
      case "bool": return [false, true];
      case "char": return ["a"];
      case "enum": return (enums[f.enum] || []).slice(0, steps.has(f.name) ? 1 : undefined);
      case "ref": return refs[f.ref] === undefined ? [] : [refs[f.ref]];
    }
    return [];
  };
  const last = fs.length - 1, at = Array.from({ length: Math.max(1, fs.length) }, () => []);
  for (const r of ent.rules || []) at[Math.max(0, ...(r.fields || []).map((n) => (idx.has(n) ? idx.get(n) : last)))]?.push(r);
  at[Math.max(0, last)].push(...(opt.extra || []));
  const row = Object.create(null); let evals = 0, worst = -1, why = "";
  if (fs.length === 0) {
    for (const rule of at[0]) {
      if (++evals > budget) return { fail: "search budget exhausted" };
      let ok; try { ok = rule.test(row) === true; } catch { ok = false; }
      if (!ok) return { fail: rule.text };
    }
    return { row };
  }
  const go = (d) => {
    if (d > last) return true;
    const f = fs[d];
    for (const v of cand(f)) {
      row[f.name] = v;
      let ok = true;
      for (const r of at[d]) {
        if (++evals > budget) return false;
        let p; try { p = r.test(row) === true; } catch { p = false; }
        if (!p) { ok = false; if (d >= worst) { worst = d; why = r.text; } break; }
      }
      if (ok && go(d + 1)) return true;
      if (evals > budget) return false;
    }
    delete row[f.name];
    return false;
  };
  if (go(0)) return { row };
  return { fail: why || (evals > budget ? "search budget exhausted" : `no candidate for a field of ${ent.name}`) };
}

// Computed values as the API sent them (the server is the truth for rollups): {name: value | {error}}.
export function decodeComputed(ent, enums, o) {
  const out = Object.create(null);
  for (const c of ent.computed || []) {
    const v = o[c.name];
    out[c.name] = v !== null && typeof v === "object" && !(v instanceof Raw) ? { error: String(v.error) } : decodeValue(c, enums, v)[0] ?? { error: "decode" };
  }
  return out;
}

// ---- v2: unique keys, workflow steps, rollups ----
// The entity's keys; the account entity's login field is implicitly unique.
export function keysOf(ent, account) {
  const ks = ent.keys || [];
  if (!account || account.entity !== ent.path || ks.some((k) => k.fields.length === 1 && k.fields[0] === account.login)) return ks;
  return [...ks, { name: "login", fields: [account.login], value: (r) => r[account.login] }];
}
const keyVal = (k, r) => {
  try { return { value: k.value(r) }; }
  catch (e) { return { error: e instanceof Trap ? e.code : "error" }; }
};
// A stored row is compared with the whole table, including later rows.
// Report the first member of a duplicate pair. A trap anywhere affects
// even the first candidate. Keys are pure, so only the earliest affected
// row needs the full diagnostic pass in keyErrors.
export function firstKeyConflict(keys, rows) {
  let first = rows.size;
  for (const key of keys) {
    const seen = new Map();
    let index = 0;
    for (const row of rows.values()) {
      const result = keyVal(key, row);
      if (result.error) return 0;
      const value = result.value;
      // Map treats NaN as equal to itself, whereas keyErrors uses ===.
      if (!Number.isNaN(value)) {
        const previous = seen.get(value);
        if (previous === undefined) seen.set(value, index);
        else if (previous === 0) return 0;
        else first = Math.min(first, previous);
      }
      index++;
    }
  }
  return first;
}
// A failed constraint evaluation is never evidence of uniqueness.
export function keyErrors(keys, row, others, bad = new Set()) {
  const out = [];
  for (const k of keys) {
    if (k.fields.some((f) => bad.has(f))) continue;
    const v = keyVal(k, row), field = k.fields[0] ?? "";
    if (v.error) { out.push({ field, message: `key ${k.name} failed: ${v.error}` }); continue; }
    // Take a fresh iterator for each key. The server owns a Map, the
    // browser owns an array, and neither needs to copy the whole table.
    for (const o of others instanceof Map ? others.values() : others) {
      if (o.id === row.id) continue;
      const w = keyVal(k, o);
      if (w.error) { out.push({ field, message: `stored key ${k.name} failed: ${w.error}` }); break; }
      if (w.value === v.value) { out.push({ field, message: k.fields.join(", ") + " must be unique" }); break; }
    }
  }
  return out;
}
export const stepCases = (ent, enums, s) => enums[(ent.fields.find((f) => f.name === s.field) || {}).enum] || [];
export const stepOk = (s, a, b) => { try { return s.test(a, b) === true; } catch { return false; } };
// Workflow violations: a new row starts in the first case; a changed value must be an allowed transition from `old`.
export function stepErrors(ent, enums, row, old, bad = new Set()) {
  const out = [];
  for (const s of ent.steps || []) {
    if (bad.has(s.field)) continue;
    const to = row[s.field];
    if (!old) { const first = stepCases(ent, enums, s)[0]; if (to !== first) out.push({ field: s.field, message: `${s.field} must start as ${first}` }); }
    else if (old[s.field] !== to && !stepOk(s, old[s.field], to)) out.push({ field: s.field, message: `${s.field} cannot change from ${old[s.field]} to ${to}` });
  }
  return out;
}
const initial = (u) => u.kind === "sum" && u.type === "float" ? 0 : 0n;
const failure = (e) => e instanceof Trap ? e.code : "error";
function accumulate(u, acc, v) {
  if (v !== null && typeof v === "object") throw new Trap(v.error);
  if (u.kind === "count") return v === true ? acc + 1n : acc;
  return u.type === "float" ? acc + v : add(acc, v);
}
function failedRollup(row, name, code) {
  Object.defineProperty(row, name, { enumerable: true, get() { throw new Trap(code); } });
}

// Copy of `row` with every rollup of `ent` set. kids(path) -> {ent, rows: iterable}. A failed aggregate
// (overflow, child computed error) is a property that throws its Trap, so only computed fields reading it fail.
export function withRollups(ent, row, kids) {
  const r = Object.assign(Object.create(null), row);
  for (const u of ent.rollups || []) {
    try { r[u.name] = rollup(u, row.id, kids(u.child)); }
    catch (e) { failedRollup(r, u.name, failure(e)); }
  }
  return r;
}
function rollup(u, id, k) {
  const stored = !u.field || k.ent.fields.some((f) => f.name === u.field);
  let acc = initial(u);
  for (const c of k.rows) {
    if (c[u.via] !== id) continue;
    const v = !u.field ? true : stored ? c[u.field] : evalComputed(k.ent, c)[u.field];
    acc = accumulate(u, acc, v);
  }
  return acc;
}

export function withCollectionRollups(ent, rows, kids) {
  if (!rows.length || !ent.rollups?.length) return rows;
  return rows.map(rollupProjector(ent, rows, kids));
}

// One request, selected parents only. Each reference streams all children
// in their original order, including those hidden from the viewer. A slot
// is numeric until its first failure; never resume that reduction.
// Project one parent at a time so ranking need not retain all projected rows.
export function rollupProjector(ent, rows, kids) {
  const groups = new Map(), selected = new Map();
  for (const u of ent.rollups) {
    if (!groups.has(u.child)) groups.set(u.child, new Map());
    const refs = groups.get(u.child);
    if (!refs.has(u.via)) refs.set(u.via, []);
    refs.get(u.via).push(u);
  }
  for (const row of rows) {
    const slots = Object.create(null);
    for (const u of ent.rollups) slots[u.name] = initial(u);
    selected.set(row.id, slots);
  }
  for (const [child, refs] of groups) for (const [via, measures] of refs) {
    try {
      const k = kids(child);
      const plan = measures.map((u) => ({
        u, computed: u.field && !k.ent.fields.some((f) => f.name === u.field),
      }));
      for (const c of k.rows) {
        const slots = selected.get(c[via]);
        if (!slots) continue;
        let values;
        for (const { u, computed } of plan) {
          const acc = slots[u.name];
          if (typeof acc === "object") continue;
          try {
            // Generated computed fields are pure. Share this child's results
            // only while visiting it, and only if a live measure needs them.
            if (computed) values ??= evalComputed(k.ent, c);
            const v = !u.field ? true : computed ? values[u.field] : c[u.field];
            slots[u.name] = accumulate(u, acc, v);
          } catch (e) { slots[u.name] = { error: failure(e) }; }
        }
      }
    } catch (e) {
      // A broken child source affects this reference, not unrelated groups.
      for (const slots of selected.values()) for (const u of measures)
        if (typeof slots[u.name] !== "object") slots[u.name] = { error: failure(e) };
    }
  }
  return (row) => {
    const r = Object.assign(Object.create(null), row), slots = selected.get(row.id);
    for (const u of ent.rollups) {
      const value = slots[u.name];
      if (typeof value === "object") failedRollup(r, u.name, value.error);
      else r[u.name] = value;
    }
    return r;
  };
}

// UTF-8 byte order is scalar order. Compare only through the first
// difference. Preserve TextEncoder's U+FFFD for an isolated surrogate.
function scalarAt(s, index) {
  const cp = s.codePointAt(index);
  return cp >= 0xd800 && cp <= 0xdfff ? 0xfffd : cp;
}

export function compareStrings(a, b) {
  const shared = Math.min(a.length, b.length);
  for (let i = 0; i < shared; i++) {
    const left = a.charCodeAt(i), right = b.charCodeAt(i);
    if (left === right && (left < 0xd800 || left > 0xdbff)) continue;
    const x = scalarAt(a, i), y = scalarAt(b, i);
    if (x !== y) return x < y ? -1 : 1;
    // Equal scalars consume the same number of UTF-16 code units.
    if (x > 0xffff) i++;
  }
  return a.length < b.length ? -1 : a.length > b.length ? 1 : 0;
}

// Local board switches must use the same reference set as the table.
export const workflowFields = (e) => e.fields.filter((f) => (e.steps || []).some((s) => s.field === f.name));
export const boardTags = (e, field) => e.view ? [] : e.fields.filter((f) => f !== field && f.name !== e.label &&
  (f.type === "enum" || f.type === "ref")).slice(0, 3);

// One block of an event stream, without its blank line. Comments and
// unknown fields are ignored. A block can carry only a new position.
export function liveBlock(text) {
  const block = { id: null, event: null, data: "" };
  for (const line of text.split("\n")) {
    const match = /^(id|event|data): (.*)$/s.exec(line); // U+2028 is data
    if (match) block[match[1]] = match[2];
  }
  return block;
}

export function windowReferences(e) {
  const refs = e.fields.filter((f) => f.type === "ref");
  if (!e.table || !refs.length) return refs;
  const displayed = new Set(e.table.map((c) => c.name));
  for (const field of workflowFields(e)) {
    for (const tag of boardTags(e, field)) displayed.add(tag.name);
  }
  return refs.filter((f) => displayed.has(f.name));
}

// Group in schema order, then visit IDs in page and field order. A Map
// preserves first use and supplies ranks for validating a readable subset.
export function windowTargets(entities, refs, rows) {
  const targets = new Map(refs.map((f) => [f.ref, new Map()]));
  for (const row of rows) for (const f of refs) {
    const ids = targets.get(f.ref), id = row[f.name];
    if (!ids.has(id)) ids.set(id, ids.size);
  }
  return entities.filter((e) => targets.has(e.path)).map((entity) => ({ entity, ids: targets.get(entity.path) }));
}

// Validate the full envelope before publishing the route. An arithmetic
// failure is local to a summary, but a malformed response cannot be trusted.
export function dashboardData(data, { entities, enums }) {
  const require = (ok) => { if (!ok) throw new Error("invalid dashboard"); };
  const keys = (o, names) => require(o && typeof o === "object" && !Array.isArray(o) &&
    !isJSONNumber(o) && Object.keys(o).length === names.length && names.every((k) => Object.hasOwn(o, k)));
  const integer = (text, signed = false) => {
    require(typeof text === "string" && /^(?:0|-?[1-9][0-9]{0,18})$/.test(text));
    const n = BigInt(text);
    require(n >= (signed ? -9223372036854775808n : 0n) && n <= 9223372036854775807n);
    return n;
  };
  keys(data, entities.map((e) => e.path));
  return entities.map((e) => {
    const tile = data[e.path];
    if (!e.dashboard) {
      keys(tile, ["count", "enums"]);
      const total = integer(tile.count), fields = e.fields.filter((f) => f.type === "enum");
      keys(tile.enums, fields.map((f) => f.name));
      for (const f of fields) {
        const values = enums[f.enum], counts = tile.enums[f.name];
        keys(counts, values);
        require(values.reduce((sum, key) => sum + integer(counts[key]), 0n) === total);
      }
      return tile;
    }
    if (tile?.error === "overflow") {
      keys(tile, ["error"]);
      return null;
    }
    keys(tile, ["inputs"]);
    keys(tile.inputs, e.dashboard.inputs.map((i) => i.name));
    const inputs = Object.create(null);
    for (const { name, kind } of e.dashboard.inputs) inputs[name] = integer(tile.inputs[name], kind === "sum");
    if (inputs.count_rows !== undefined) {
      const subtotals = new Map();
      for (const { name, kind, field } of e.dashboard.inputs) {
        if (kind !== "bool" && kind !== "case") continue;
        const n = (subtotals.get(field) ?? 0n) + inputs[name];
        require(n <= inputs.count_rows);
        subtotals.set(field, n);
      }
    }
    return inputs;
  });
}

function dashboardTile(h, enums, e, inputs) {
  const open = h("a", { href: "#/" + e.path }, e.name);
  if (!e.dashboard) {
    return h("div", {}, h("h3", {}, open), h("p", { class: "big" }, inputs.count),
      e.fields.filter((f) => f.type === "enum").map((f) => h("div", {},
        h("p", {}, h("strong", {}, f.name)),
        enums[f.enum].map((c) => h("p", {}, `${c}: ${inputs.enums[f.name][c]}`)))));
  }
  try {
    if (!inputs) throw new Trap("overflow");
    const summary = e.dashboard.render(inputs);
    return h("div", { class: "summary" + (summary.highlight ? " is-highlighted" : "") },
      h("div", { class: "view-line" }, h("h2", {}, summary.title), open),
      h("p", { class: "big" }, summary.value), summary.detail && h("p", {}, summary.detail));
  } catch {
    return h("div", { class: "summary" }, h("h3", {}, open), h("p", { role: "status" }, "Summary unavailable"));
  }
}

export function dashboardView(h, { app, enums, entities }, tiles) {
  return h("div", {}, h("h1", {}, app.title), h("div", { class: "grid" }, entities.map((e, i) => dashboardTile(h, enums, e, tiles[i]))));
}

// ---- private device records (browser only, explicit calls only) ----
// One encrypted text per public scope. The caller keeps the key elsewhere.
// Nothing here stores, logs or sends it. The scope and the ciphertext
// length stay visible to anything that can read this origin's storage.
const DEVICE_FORMAT = "spx-device-v1", DEVICE_TEXT_MAX = 65536, DEVICE_IV = 12, DEVICE_TAG = 16;
const toHex = (bytes) => Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
const fromHex = (hex) => Uint8Array.from({ length: hex.length / 2 }, (_, i) => parseInt(hex.slice(2 * i, 2 * i + 2), 16));
const deviceRequire = (ok) => { if (!ok) throw new Error("invalid device record"); };
// Every failure looks the same, whether the key, record or storage was at fault.
async function deviceOperation(work) {
  try { return await work(); } catch { throw new Error("device record unavailable"); }
}

export function newDeviceKey() {
  deviceRequire(globalThis.isSecureContext && globalThis.crypto?.subtle);
  return toHex(crypto.getRandomValues(new Uint8Array(32)));
}

async function deviceCipher(scope, key) {
  deviceRequire(globalThis.isSecureContext && globalThis.crypto?.subtle);
  deviceRequire(typeof scope === "string" && /^[a-zA-Z0-9._:-]{1,160}$/.test(scope));
  deviceRequire(typeof key === "string" && /^[0-9a-f]{64}$/.test(key));
  const secret = await crypto.subtle.importKey("raw", fromHex(key), "AES-GCM", false, ["encrypt", "decrypt"]);
  const params = (iv) => ({ name: "AES-GCM", iv, tagLength: 8 * DEVICE_TAG,
    additionalData: new TextEncoder().encode(DEVICE_FORMAT + "\n" + scope) });
  return {
    async seal(text) {
      // Reject a lone surrogate here. TextEncoder would silently replace it.
      deviceRequire(typeof text === "string" && text.length <= DEVICE_TEXT_MAX &&
        !BAD_SURROGATE.test(text) && len(text) <= BigInt(DEVICE_TEXT_MAX));
      const iv = crypto.getRandomValues(new Uint8Array(DEVICE_IV));
      const body = await crypto.subtle.encrypt(params(iv), secret, new TextEncoder().encode(text));
      return toHex(iv) + toHex(new Uint8Array(body));
    },
    async open(sealed) {
      const overhead = DEVICE_IV + DEVICE_TAG;
      deviceRequire(typeof sealed === "string" && sealed.length % 2 === 0 && sealed.length >= 2 * overhead &&
        sealed.length <= 2 * (overhead + DEVICE_TEXT_MAX) && /^[0-9a-f]+$/.test(sealed));
      const bytes = fromHex(sealed);
      const body = await crypto.subtle.decrypt(params(bytes.subarray(0, DEVICE_IV)), secret, bytes.subarray(DEVICE_IV));
      // ignoreBOM keeps a leading U+FEFF in the text.
      return new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(body);
    },
  };
}

// Run one transaction on its own connection. `work` only queues requests,
// so no await can end the transaction early. It may return a request whose
// result is wanted. Success means the transaction completed.
async function deviceTransaction(mode, work) {
  const db = await new Promise((resolve, reject) => {
    const request = indexedDB.open(DEVICE_FORMAT, 1);
    request.onupgradeneeded = () => request.result.createObjectStore("records");
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
  try {
    return await new Promise((resolve, reject) => {
      const tx = db.transaction("records", mode, { durability: "strict" });
      tx.onabort = () => reject(tx.error ?? new Error("aborted"));
      const request = work(tx.objectStore("records"), tx);
      tx.oncomplete = () => resolve(request?.result);
    });
  } finally { db.close(); }
}

// Each seal has a fresh IV, so the sealed string identifies one exact write
// even when two writes carry the same text.
function deviceSnapshot(scope, cipher, sealed, text) {
  return Object.freeze({
    text,
    // Cooperating clients can check freshness inside a Web Lock before a
    // remote operation. Replacement always repeats the comparison atomically.
    isCurrent: () => deviceOperation(async () =>
      await deviceTransaction("readonly", store => store.get(scope)) === sealed),
    replace: (nextText) => deviceOperation(async () => {
      const next = await cipher.seal(nextText);
      await deviceTransaction("readwrite", (store, tx) => {
        const current = store.get(scope);
        current.onsuccess = () => {
          if (current.result === sealed) store.put(next, scope);
          else tx.abort();
        };
      });
      return deviceSnapshot(scope, cipher, next, nextText);
    }),
  });
}

export const createDeviceRecord = (scope, key, text) => deviceOperation(async () => {
  const cipher = await deviceCipher(scope, key), sealed = await cipher.seal(text);
  // add() aborts on any existing entry, including an unreadable one.
  await deviceTransaction("readwrite", (store) => { store.add(sealed, scope); });
  return deviceSnapshot(scope, cipher, sealed, text);
});

export const openDeviceRecord = (scope, key) => deviceOperation(async () => {
  const cipher = await deviceCipher(scope, key);
  const sealed = await deviceTransaction("readonly", (store) => store.get(scope));
  return deviceSnapshot(scope, cipher, sealed, await cipher.open(sealed));
});
