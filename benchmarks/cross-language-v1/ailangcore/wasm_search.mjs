// Trusted local compiler captures only. Append one export in a private copy.
// The worker and all of its callees, locals, imports and memory stay intact.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";

const inputs = process.argv.slice(2);
assert.equal(inputs.length, 4, "expected old/new Web then old/new packed modules");
const digest = data => createHash("sha256").update(data).digest("hex");
function expose(module, index) {
  let pos = 8;
  function u32() {
    let n = 0;
    for (let i = 0; i < 5; i++) {
      const v = module[pos++];
      n += (v & 127) * 128 ** i;
      if (v < 128) return n;
    }
    throw Error("section length");
  }
  while (pos < module.length) {
    const start = pos, id = module[pos++], len = u32();
    if (id !== 7) { pos += len; continue; }
    assert.equal(module[pos], 2);
    const extra = Buffer.from([5, ...Buffer.from("probe"), 0, index]);
    assert.ok(len + extra.length < 128 && index < 128);
    return Buffer.concat([module.subarray(0, start),
      Buffer.from([7, len + extra.length, 3]), module.subarray(pos + 1, pos + len),
      extra, module.subarray(pos + len)]);
  }
  throw Error("exports missing");
}

function load(path, packed) {
  const input = readFileSync(path);
  const original = new WebAssembly.Module(input);
  const imports = WebAssembly.Module.imports(original);
  assert.equal(imports.length, packed ? 11 : 18);
  const env = Object.create(null);
  for (const { module, name, kind } of imports) {
    assert.equal(module, "env");
    assert.equal(kind, "function");
    env[name] = () => assert.fail("unexpected call " + name);
  }
  const fallback = [];
  if (!packed) env.spx_string_contains_v1 = (a,b) => { fallback.push([a,b]); return 1; };
  const exposed = expose(input, packed ? 12 : 46);
  const wasm = new WebAssembly.Module(exposed);
  assert.deepEqual(WebAssembly.Module.imports(wasm), imports);
  const { probe, __spx_byte_memory: memory } = new WebAssembly.Instance(wasm, {env}).exports;
  const bytes = Buffer.from(memory.buffer);
  const carrier = (ptr, n) => packed
    ? BigInt(n) << 32n | BigInt(ptr)
    : BigInt(ptr) << 32n | BigInt(n);
  const end = packed ? bytes.length : 262144, base = end - 65536;
  if (!packed) {
    const valid = carrier(base, 0);
    assert.equal(probe(0n, valid), 1);
    assert.equal(probe(valid, 0n), 1);
    assert.deepEqual(fallback, [[0n, valid], [valid, 0n]]);
    fallback.length = 0;
  }
  function prepare(a,b,alias) {
    const x = alias ? end - a.length : base + 1;
    const y = end - b.length;
    a.copy(bytes, x);
    if (!alias) b.copy(bytes, y);
    else assert.ok(bytes.subarray(y, end).equals(b));
    const lhs = carrier(x, a.length), rhs = carrier(y, b.length);
    return () => probe(lhs, rhs);
  }
  return { prepare, bytes, fallback, size: input.length, sha256: digest(input) };
}

const report = { node: process.version, profiles: [] };
let seed = 0x31a7de;
function random(n) {
  seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
  return (seed >>> 8) % n;
}
function controls(workers) {
  let count = 0;
  function test(a,b,alias=false) {
    const expected = Number(a.includes(b));
    for (const {prepare, bytes, fallback} of workers) {
      const run = prepare(a,b,alias);
      const region = bytes.subarray(196608, 262144);
      const before = Buffer.from(region);
      assert.equal(run(), expected, "case " + count);
      assert.equal(fallback.length, 0);
      assert.ok(region.equals(before), "literal or view write");
    }
    count++;
  }
  for (const a of ["", "é", "éaa\0é", "éééééé", "\ufefflonger string", "a".repeat(67)]) {
    const text = Buffer.from(a);
    for (let i=0; i<=text.length; i++) test(text, text.subarray(i), true);
  }
  for (let period = 1; period <= 17; period++) {
    const p = Buffer.from(Array.from({length:period}, (_,i) => i % 3 + (i === 0 ? 128 : 0)));
    const a = Buffer.concat(Array(130).fill(p));
    for (const length of [1, 7, 8, 9, 10, 15, 16, 17, 31, 32, 63, 64, 101]) {
      const b = Buffer.from(a.subarray(period-1,period-1+length));
      test(a,b);
      for (const pos of [0, length >> 1, length-1]) {
        const c = Buffer.from(b);
        c[pos] ^= 255;
        test(a,c);
      }
    }
  }
  for (let i = 0; i < 4096; i++) {
    const alphabet = [2,3,7,256][i%4];
    const make = n => Buffer.from(Array.from({length:n}, () => random(alphabet)));
    const a = make(random(192)), b = make(random(90));
    if (b.length <= a.length && (i & 4)) b.copy(a, random(a.length - b.length + 1));
    test(a,b);
  }
  return count;
}

function clock(run, expected, repetitions) {
  let sum = 0;
  const start = process.hrtime.bigint();
  for (let i = 0; i < repetitions; i++) sum += run();
  const elapsed = process.hrtime.bigint() - start;
  assert.equal(sum, expected * repetitions);
  return Math.round(Number(elapsed) / repetitions);
}
function measure(workers,a,b,label,repetitions) {
  const expected = Number(a.includes(b)), times = [[],[]];
  const runs = workers.map(w => w.prepare(a,b,false));
  for (const run of runs) clock(run,expected,4);
  for (let i=0; i<11; i++) {
    for (const j of [i%2,1-i%2]) times[j].push(clock(runs[j],expected,repetitions));
  }
  for (const w of workers) assert.equal(w.fallback.length,0);
  return {label,bytes:a.length,needle:b.length,expected,repetitions,times,
    medians:times.map(row => [...row].sort((a,b) => a-b)[5])};
}

for (const packed of [false,true]) {
  const workers = (packed ? inputs.slice(2) : inputs.slice(0,2)).map(p=>load(p,packed));
  seed = 0x31a7de;
  const count = controls(workers);
  const trials = [measure(workers,Buffer.from("a=1&b=2&c=3"),Buffer.from("&c="),"short",10000)];
  for (const n of [4096,8192,16384]) {
    const b = Buffer.from("é".repeat(n/8-1)+"ê");
    for (const late of [false,true]) {
      const a = Buffer.from("é".repeat(n/2-1)+(late ? "ê":"é"));
      trials.push(measure(workers,a,b,late?"late":"miss",1));
    }
  }
  report.profiles.push({packed, count, modules:workers.map(({size,sha256})=>({size,sha256})),trials});
}
console.log(JSON.stringify(report,null,2));
