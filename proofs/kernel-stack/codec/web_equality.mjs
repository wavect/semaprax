// WebEquality.lean companion. Authenticate just the relevant declarations and
// bodies in two CLI captures. Only the extracted helpers and comparison gates
// run, with synthetic memory, address resolution and a counted host fallback.
// No input module is instantiated. No receipt or allocation claim is made.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";

const hex = text => Buffer.from(text, "hex");
const magic = hex("0061736d01000000");
function pin(data, digest, what) {
  assert.equal(createHash("sha256").update(data).digest("hex"), digest, what);
}
function reader(data) {
  let pos = 0;
  function take(n) {
    assert.ok(n <= data.length - pos);
    pos += n;
    return data.subarray(pos - n, pos);
  }
  function count() {
    let n = 0;
    for (let i = 0; i < 5; i++) {
      const b = take(1)[0];
      n += (b & 127) * 128 ** i;
      if (b < 128) {
        assert.ok(n <= 0xffffffff && (i === 0 || b !== 0));
        return n;
      }
    }
    throw new Error("bad Wasm length");
  }
  return { take, count, bytes: () => take(count()), done: () => pos === data.length };
}
function locate(body, pattern) {
  const pos = body.indexOf(pattern);
  assert.notEqual(pos, -1);
  assert.equal(pos, body.lastIndexOf(pattern));
  return pos;
}

function extract(path, neq) {
  const raw = readFileSync(path);
  const mod = new WebAssembly.Module(raw);
  assert.equal(WebAssembly.Module.imports(mod).length, 18);
  const src = reader(raw);
  assert.deepEqual(src.take(8), magic);
  const sections = new Map();
  while (!src.done()) {
    const id = src.take(1)[0], payload = src.bytes();
    if (id !== 0) {
      assert.ok(!sections.has(id));
      sections.set(id, payload);
    }
  }
  // 18 imports including env.spx_string_starts_with_v1 at 16, worker 18,
  // export semaprax_main at 19, address 21, same_bytes 44, starts_with 45.
  pin(sections.get(1), "ebc3ca390f890ffd6ac286c2f3558f9511fded06caba131321c986779f922067", "types");
  pin(sections.get(2), "c0c64800b36c146fd091628d721a18e1437db0a874157190325e0b0a093901ef", "imports");
  pin(sections.get(3), "d3baca52a0d2c30795218faac45609567b8739bfe506e441364a16ac8487d82c", "functions");
  pin(sections.get(7), "4d4c5c819225d0cdcb230bbcdefb650f6f16c1ea99afdd4c7d5c7343aba55df9", "exports");
  const code = reader(sections.get(10));
  assert.equal(code.count(), 30);
  const bodies = Array.from({ length: 30 }, () => code.bytes());
  assert.ok(code.done());
  const body = i => bodies[i - 18];
  pin(body(19), "d2ea23989f0a967bb68ccdc57958ca7400af86745754c7a02f68fec8cfc1279b", "wrapper → 18");
  pin(body(18), neq ? "db8387bf2e8883bbb4811d11f449e247190a218016d1ab1cafcbd4faf8c2b8b2"
                    : "6afaebae43a61ebfd0041aa9c4fc1c6068aeb644b522c587ce6266f6d618be00", "worker → 45");
  pin(body(21), "e83a9d170e57a7bca573ee20a4f4c68e085832175611e3effe3a97c400f5e707", "address");
  pin(body(44), "575b7a443cc0c32c9cce2ba56b55ee523e1828d76ed1f738d6d0805ed69cac7a", "same_bytes");
  pin(body(45), "b748b12550ea3a962e7d7376c7b9360e834c26a88187f8501e94080088132805", "starts_with → 21/16/44");
  // Include local.set 10 after the length gate and optional i32.eqz.
  const gate = hex("200ba7200ca747047f410005200b200c102d0b" + (neq ? "45" : "") + "210a");
  const from = locate(body(18), gate);
  return { same: body(44), starts: body(45), gate: body(18).subarray(from, from + gate.length) };
}

function vector(items) {
  const n = items.length;
  assert.ok(n < 16384);
  return [...(n < 128 ? [n] : [128 | (n & 127), n >> 7]), ...items];
}

// Keep original call indices. Feed local 11/12 from the two i64 arguments
// and read result local 10. Unused import slots trap if reached.
function harness(same, starts, eq, ne) {
  const compare = gate => [
    2, 9, 127, 2, 126, ...hex("2000210b2001210c"), ...gate, 32, 10, 11,
  ];
  const bodies = [same, starts, compare(eq), compare(ne)];
  const imports = Array.from({ length: 44 }, (_, i) =>
    [1, 101, 1, i === 16 ? 104 : i === 21 ? 97 : 120, 0, i === 16 ? 1 : 2]);
  const exports = [..."speq"].flatMap((c, i) => [1, c.charCodeAt(0), 0, 44 + i]);
  const module = new WebAssembly.Module(Uint8Array.from([
    ...magic,
    1, ...vector([3, ...hex("60037f7f7f017f60027e7e017f60017e017f")]),
    2, ...vector([44, ...imports.flat()]),
    3, ...vector([4, 0, 1, 1, 1]),
    5, ...vector([1, 1, 1, 1]),
    7, ...vector([5, ...exports, 1, 109, 2, 0]),
    10, ...vector([4, ...bodies.flatMap(vector)]),
  ]));
  const trace = [];
  const { s, p, e, q, m } = new WebAssembly.Instance(module, { e: {
    x() { throw new Error("unexpected import"); },
    a(word) { trace.push(word); return Number(word >> 32n); },
    h(x, y) { trace.push("fallback", x, y); return 1; },
  } }).exports;
  return { s, p, e, q, trace, bytes: Buffer.from(m.buffer) };
}

assert.equal(process.argv.length, 4, "usage: node web_equality.mjs eq/app.wasm neq/app.wasm");
const { same, starts, gate } = extract(process.argv[2], false);
const ne = extract(process.argv[3], true);
assert.deepEqual(ne.same, same);
assert.deepEqual(ne.starts, starts);
const { s, p, e, q, bytes, trace } = harness(same, starts, gate, ne.gate);
const carrier = (ptr, n) => BigInt(ptr) << 32n | BigInt(n);
let cases = 0;
function check(a, n, b, k) {
  const before = Buffer.from(bytes);
  const left = before.subarray(a, a + n), right = before.subarray(b, b + k);
  assert.equal(left.length, n);
  assert.equal(right.length, k);
  const equal = Number(left.equals(right)), x = carrier(a, n), y = carrier(b, k);
  if (n === k) assert.equal(s(a, b, n), equal);
  trace.length = 0;
  assert.equal(p(x, y), Number(left.subarray(0, k).equals(right)));
  assert.deepEqual(trace, [x, y]);
  for (const [fn, result] of [[e, equal], [q, 1 - equal]]) {
    trace.length = 0;
    assert.equal(fn(x, y), result);
    assert.deepEqual(trace, n === k ? [x, y] : []);
  }
  assert.ok(before.equals(bytes), "comparison wrote memory");
  cases++;
}

const a = 3, b = 101;
for (const n of [0, 1, 7, 8, 9, 15, 16, 17]) {
  bytes.fill(0x61);
  const end = bytes.length - n;
  check(a, n, end, n);
  check(a, n, a, n);
  check(a, n, a + 1, n);
  for (let i = 0; i < n; i++) {
    bytes[end + i] ^= 1;
    check(a, n, end, n);
    bytes[end + i] ^= 1;
  }
}
for (const [x, y] of [["abc", "ab"], ["ab", "abc"], ["", "x"], ["é\0", "é\0"],
                       ["é", "e\u0301"], ["\ufeffx", "x"], ["😀", "😁"]]) {
  check(a, bytes.write(x, a), b, bytes.write(y, b));
}
// Only the unresolved-address dispatch is tested here, not the JS fallback.
trace.length = 0;
const missing = carrier(0, 3), live = carrier(b, 3);
assert.equal(e(missing, live), 1);
assert.deepEqual(trace, [missing, live, "fallback", missing, live]);
assert.throws(() => s(a, bytes.length - 7, 8), WebAssembly.RuntimeError);
// A mismatch in the first chunk stops before the out-of-range tail.
bytes.copy(bytes, bytes.length - 8, a, a + 8);
bytes[bytes.length - 1] ^= 1;
assert.equal(s(a, bytes.length - 8, 9), 0);
bytes[bytes.length - 1] ^= 1;
assert.throws(() => s(a, bytes.length - 8, 9), WebAssembly.RuntimeError);

function mutate(body, pattern, index, value) {
  const changed = Buffer.from(body);
  changed[locate(body, hex(pattern)) + index] = value;
  return changed;
}
// Understep both pointers, so the final byte is skipped after a full chunk.
const left7 = mutate(same, "200041086a2100", 3, 7);
const stride = harness(mutate(left7, "200141086a2101", 3, 7), starts, gate, ne.gate);
stride.bytes[b + 8] = 1;
assert.equal(stride.s(a, b, 9), 1);
const tail = harness(mutate(same, "20012d000047", 5, 0x46), starts, gate, ne.gate);
assert.equal(tail.s(a, b, 7), 0); // incorrectly treats equal tail bytes as a mismatch
const noLength = harness(same, starts, hex("200b200c102d210a"), ne.gate);
assert.equal(noLength.e(carrier(a, 3), carrier(b, 2)), 1); // accepts a proper prefix
console.log(`Web equality: ${cases} cases, host dispatch, bounds and three mutations passed`);
