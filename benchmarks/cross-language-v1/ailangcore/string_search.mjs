// Run only with trusted browser_runtime.js templates or emitted Toolkit loaders. This measures the
// Web host imports, excluding compilation, carrier setup and first validation.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';

const toolkit = process.argv[2] === '--toolkit';
const [before, after] = process.argv.slice(toolkit ? 3 : 2);
if (!before || !after) throw Error('usage: node string_search.mjs [--toolkit] BEFORE_JS AFTER_JS');
const output = 65536;
const stale = 0x123456789abcdefn;

// Expose the private factory only in the measurement copy. Use the actual
// generated imports and limits, reusing one memory but no tokens across pairs.
async function toolkitHost(template, path) {
  const source = template + '\nexport { createArena, DESCRIPTOR };\n';
  const module = await import('data:text/javascript;base64,' + Buffer.from(source).toString('base64'));
  assert.equal(module.DESCRIPTOR.profile, 'text-toolkit-v1');
  assert.deepEqual(module.DESCRIPTOR.capabilities, []);
  const wasm = readFileSync(join(dirname(path), 'toolkit.wasm'));
  const runtime = await module.instantiate(new Uint8Array(wasm));
  for (let i = 0; i < 2; i++) assert.equal(runtime.call('app.main').value, 2n);
  const memory = new WebAssembly.Memory({ initial: 4, maximum: 4 });
  const slot = new DataView(memory.buffer, 0, 8);
  function inputs(text, needle) {
    let poisoned = false;
    function fail() { poisoned = true; throw Error('poisoned arena'); }
    const arena = module.createArena(fail, () => poisoned, {});
    arena.bind(memory);
    arena.begin();
    const env = arena.imports;
    assert.equal(typeof env.spx_string_find_v2, 'function');
    assert.equal(env.spx_file_read_text_v2, undefined);
    function own(bytes) {
      new Uint8Array(memory.buffer, 196608).set(bytes);
      const carrier = env.literal(196608, bytes.length);
      assert.notEqual(carrier, 0n);
      return carrier;
    }
    const a = own(text), b = own(needle);
    return {
      find: from => env.spx_string_find_v2(a, b, from, 0),
      contains: () => env.contains(a, b),
      drop() {
        env.drop(b);
        env.drop(a);
        assert.equal(arena.settle(0), null);
        arena.begin();
        assert.throws(() => env.contains(a, b), /poisoned arena/);
      },
    };
  }
  return { inputs, slot, sha256: createHash('sha256').update(template).digest('hex') };
}

async function host(path) {
  const template = readFileSync(path, 'utf8');
  if (toolkit) return toolkitHost(template, path);
  assert.equal(template.split('__SEMAPRAX_OWNED_EXPORTS__').length, 2);
  const source = template.replace('__SEMAPRAX_OWNED_EXPORTS__', '{}') +
    '\nexport { createByteDataRuntime };\n';
  const module = await import('data:text/javascript;base64,' + Buffer.from(source).toString('base64'));
  const runtime = module.createByteDataRuntime({ maxOwnedByteEntries: 2 });
  const memory = new WebAssembly.Memory({ initial: 2, maximum: 2 });
  runtime.bind({ exports: { __spx_byte_memory: memory } });
  const slot = new DataView(memory.buffer, output, 8);
  const env = runtime.imports;
  function own(bytes) {
    assert.ok(bytes.length <= output);
    new Uint8Array(memory.buffer).set(bytes);
    // Copy from byte zero before staging the next input over it.
    const handle = env.spx_bytes_copy(BigInt(bytes.length));
    assert.notEqual(handle, 0n);
    return handle;
  }
  function inputs(text, needle) {
    const a = own(text), b = own(needle);
    return {
      find: from => env.spx_string_find_v2(a, b, from, output),
      contains: () => env.spx_string_contains_v1(a, b),
      drop() { env.spx_bytes_drop(b); env.spx_bytes_drop(a); },
    };
  }
  return { inputs, slot, sha256: createHash('sha256').update(template).digest('hex') };
}

const hosts = { before: await host(before), after: await host(after) };
let pairs = 0, offsets = 0;
function compare(text, needle) {
  const a = Buffer.from(text), b = Buffer.from(needle);
  const want = a.includes(b) ? 1 : 0;
  for (const { inputs, slot } of Object.values(hosts)) {
    const pair = inputs(a, b);
    assert.equal(pair.contains(), want);
    for (let from = -1; from <= a.length + 1; from++) {
      const bad = from < 0 || from > a.length;
      slot.setBigInt64(0, stale, true);
      assert.equal(pair.find(BigInt(from)), bad ? 23 : 0);
      assert.equal(slot.getBigInt64(0, true), bad ? stale : BigInt(a.indexOf(b, from)),
        JSON.stringify({ text, needle, from }));
    }
    pair.drop();
    if (!toolkit) assert.throws(pair.contains, /stale or malformed/);
  }
  pairs++;
  offsets += a.length + 3;
}

function words(limit) {
  const all = [''];
  for (let i = 0; all[i].length < limit; i++) all.push(all[i] + 'a', all[i] + 'b');
  return all;
}
const needles = words(4);
for (const text of words(6)) for (const needle of needles) compare(text, needle);
for (const word of ['a', 'aba', 'aababb', 'é', '🙂中', 'e\u0301\0']) {
  const periodic = word.repeat(10);
  compare('x' + periodic, word.repeat(4));
  compare(periodic, word.repeat(4) + 'x');
  compare(periodic + 'x', word.repeat(4) + 'x');
  compare(periodic, 'x' + word.repeat(4));
}
let seed = 3157;
function random(n) {
  seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
  return Math.floor(seed * n / 4294967296);
}
const alphabet = ['a', 'b', 'é', 'ê', '中', '🙂', '\u0301', '\0', '\ufeff', '\u{10ffff}'];
for (let i = 0; i < 1000; i++) {
  const width = 2 + random(alphabet.length - 1);
  const sample = n => Array.from({ length: n }, () => alphabet[random(width)]);
  const text = sample(random(48)), start = random(text.length + 1);
  const needle = i % 2 ? sample(random(14)) : text.slice(start, start + random(14));
  compare(text.join(''), needle.join(''));
}
for (const { inputs, slot } of Object.values(hosts)) {
  const invalid = Buffer.from([0xc3]), empty = Buffer.alloc(0);
  for (const args of [[invalid, empty], [empty, invalid]]) {
    if (toolkit) {
      // The standalone host checks UTF-8 while minting the literal.
      assert.throws(() => inputs(...args), /poisoned arena/);
      continue;
    }
    const pair = inputs(...args);
    slot.setBigInt64(0, stale, true);
    assert.throws(() => pair.find(-1n), /UTF-8 invariant/);
    assert.throws(pair.contains, /UTF-8 invariant/);
    assert.equal(slot.getBigInt64(0, true), stale);
    pair.drop();
  }
}

const warmup = 4, rounds = 11;
const trials = [];
for (const n of [2048, 4096, 8192]) {
  for (const late of [false, true]) {
    const text = Buffer.from('é'.repeat(n - 1) + (late ? 'ê' : 'é'));
    const needle = Buffer.from('é'.repeat(n / 4 - 1) + 'ê');
    const expected = text.indexOf(needle);
    assert.equal(expected, late ? text.length - needle.length : -1);
    const pairs = { before: hosts.before.inputs(text, needle), after: hosts.after.inputs(text, needle) };
    for (const op of ['find', 'contains']) {
      const ns = { before: [], after: [] };
      for (let i = -warmup; i < rounds; i++) {
        for (const key of i % 2 ? ['after', 'before'] : ['before', 'after']) {
          const call = pairs[key][op], slot = hosts[key].slot;
          slot.setBigInt64(0, stale, true);
          const start = process.hrtime.bigint();
          const result = call(0n);
          const elapsed = Number(process.hrtime.bigint() - start);
          if (op === 'find') {
            assert.equal(result, 0);
            assert.equal(slot.getBigInt64(0, true), BigInt(expected));
          } else assert.equal(result, Number(late));
          if (i >= 0) ns[key].push(elapsed);
        }
      }
      const median = samples => [...samples].sort((a, b) => a - b)[Math.floor(rounds / 2)];
      trials.push({ op, textBytes: text.length, needleBytes: needle.length, expected,
        beforeNs: median(ns.before), afterNs: median(ns.after), ns });
    }
    pairs.before.drop();
    pairs.after.drop();
  }
}
console.log(JSON.stringify({ node: process.version, before: hosts.before.sha256,
  after: hosts.after.sha256, pairs, offsets, warmup, rounds, trials }, null, 2));
