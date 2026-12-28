// node range_words.mjs /path/to/string_emit
// Trusted local capture only. string_emit.rs runs check and wasm::emit_module.
// No public usize ABI is assumed. Compare all 64 bits inside the module.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";

assert.equal(process.argv.length, 3, "pass the compiled string_emit.rs binary");
const names = ["add", "sub", "mul", "div", "rem", "neg", "contract_fail"];
const min = -(1n << 63n), max = -min - 1n, umax = (1n << 64n) - 1n;

// Decode the arithmetic instructions and direct calls of the source function.
// Skip immediates, including signed constants and block result types, so their
// payloads can never satisfy an opcode assertion. The engine validates first.
function inspect(bytes) {
  let pos = 8;
  function byte() {
    assert.ok(pos < bytes.length);
    return bytes[pos++];
  }
  function leb() {
    let n = 0, scale = 1, b;
    do {
      b = byte();
      n += (b & 127) * scale;
      scale *= 128;
    } while (b & 128);
    return n; // only lengths, counts and call indices are used
  }
  for (;;) {
    const id = byte(), size = leb();
    if (id === 10) break;
    pos += size;
  }
  assert.equal(leb(), 2, "one function and its entry wrapper");
  const size = leb(), end = pos + size;
  for (let groups = leb(); groups > 0; groups--) {
    leb();
    byte();
  }
  const ops = [], calls = [];
  while (pos < end) {
    const op = byte();
    if (op === 0x10) calls.push(names[leb()]);
    else if (op === 0x04 || (op >= 0x20 && op <= 0x24) || op === 0x41 || op === 0x42) leb();
    else if (op >= 0x7c && op <= 0x82) ops.push(op);
    else assert.ok([0, 5, 11, 0x1a].includes(op) || (op >= 0x45 && op <= 0x8a),
      "unexpected instruction " + op.toString(16));
  }
  assert.equal(pos, end);
  return { ops, calls };
}

// Signed failures use the original operands. The unsigned path deliberately
// synthesizes a signed failure with these same witnesses. A trap is never a
// successful control, nor may the host perform arithmetic for a successful run.
const failures = [
  null, ["add", max, 1n], ["sub", min, 1n], ["mul", max, 2n],
  ["div", 1n, 0n], ["div", min, -1n], ["rem", 1n, 0n], ["rem", min, -1n],
];
let runs = 0, refused = 0;
function probe(unsigned, expr, expected, ops, calls = []) {
  const failed = typeof expected === "number";
  const body = unsigned ? `if (${expr}) == ${failed ? 0 : expected}usize { 1 } else { 0 }` : expr;
  const input = `module test.words;\n@id("app.main") fn main() -> i64 { ${body} }\n`;
  const bytes = execFileSync(process.argv[2], [], { input, timeout: 15000 });
  const module = new WebAssembly.Module(bytes);
  assert.deepEqual(WebAssembly.Module.imports(module),
    names.map(name => ({ module: "env", name: "spx_" + name, kind: "function" })), expr);
  assert.deepEqual(inspect(bytes), { ops, calls: ["contract_fail", ...calls] }, expr);
  const witness = {};
  const env = Object.fromEntries(names.map(name => ["spx_" + name, (...args) => {
    assert.ok(failed, "unexpected import for " + expr);
    assert.deepEqual([name, ...args], failures[expected], expr);
    throw witness;
  }]));
  const { semaprax_main: main } = new WebAssembly.Instance(module, { env }).exports;
  assert.equal(main.length, 0);
  if (failed) {
    assert.throws(() => main(), error => error === witness, expr);
    refused++;
  } else {
    assert.equal(main(), unsigned ? 1n : expected, expr);
  }
  runs++;
}

const i = (...args) => probe(false, ...args);
const u = (...args) => probe(true, ...args);
const add = 0x7c, sub = 0x7d, mul = 0x7e, divS = 0x7f, divU = 0x80, remS = 0x81, remU = 0x82;

// All five operations in each lane without any arithmetic import call sites.
i(`${max - 1n} + 1`, max, [add]);
i(`${min} * 1`, min, [mul]);
i("(0 - 7) / 3", -2n, [sub, divS]);
i("(0 - 7) % 3", -1n, [sub, remS]);
u(`${umax}usize - 1usize + 1usize`, umax, [sub, add]);
u(`${umax}usize * 1usize`, umax, [mul]);
u(`${umax}usize / 2usize`, umax / 2n, [divU]);
u(`${umax}usize % 3usize`, umax % 3n, [remU]);

// Checked signed guards include wrapping adds for the 0/-1 test and
// multiplication's narrow fast path, plus a signed divide-back check.
const checkedMul = [mul, add, add, add, divS];
i(`${max} + 1`, 1, [add], ["add"]);
i(`${min} - 1`, 2, [sub], ["sub"]);
i(`${max} * 2`, 3, checkedMul, ["mul"]);
i("1 / 0", 4, [add, divS], ["div"]);
i(`${min} / (0 - 1)`, 5, [sub, add, divS], ["div"]);
i("1 % 0", 6, [add, remS], ["rem"]);
i(`${min} % (0 - 1)`, 7, [sub, add, remS], ["rem"]);
u(`${umax}usize + 1usize`, 1, [add], ["add"]);
u("0usize - 1usize", 2, [sub], ["sub"]);
u(`${umax}usize * ${umax}usize`, 3, [divU, mul], ["mul"]);
u("1usize / 0usize", 4, [divU], ["div"]);
u("1usize % 0usize", 6, [remU], ["rem"]);

// An if-expression has the full type interval. The checked paths must also
// succeed directly, including unsigned multiplication by zero.
i("(if true { 7 } else { 0 }) * 3", 21n, checkedMul, ["mul"]);
i("7 / (if true { 3 } else { 0 })", 2n, [add, divS], ["div"]);
u(`${umax}usize * (if true { 0usize } else { 2usize })`, 0n, [divU, mul], ["mul"]);
u(`${umax}usize / (if true { 2usize } else { 0usize })`, umax / 2n, [divU], ["div"]);

// Raw parent, checked parent with two faults in either order, and a right-only fault.
i("(1 / 0) * 0", 4, [add, divS, mul], ["div"]);
i("(1 / 0) + (1 % 0)", 4, [add, divS, add, remS, add], ["div", "rem", "add"]);
i("(1 % 0) + (1 / 0)", 6, [add, remS, add, divS, add], ["rem", "div", "add"]);
u("1usize + (1usize % 0usize)", 6, [remU, add], ["rem", "add"]);

// A successful checked division must leave the outer overflow observable.
i(`(${max} / (if true { 1 } else { 0 })) + 1`, 1, [add, divS, add], ["div", "add"]);
u("0usize * (1usize / 0usize)", 4, [divU, mul], ["div"]);

console.log(JSON.stringify({ modules: runs, success: runs - refused, refused }));
