// Count rank reads made by host drops, separately from any elapsed-time trial.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { resolve } from 'node:path';

const [before, after] = process.argv.slice(2);
if (!before || !after) throw Error('usage: node drop_lookups.mjs BEFORE_WEB AFTER_WEB');
const hash = data => createHash('sha256').update(data).digest('hex');
const edit = (js, marker, replacement) => {
  assert.equal(js.split(marker).length, 2, String(marker));
  return js.replace(marker, () => replacement);
};

async function measure(dir) {
  const wasm = readFileSync(resolve(dir, 'app.wasm'));
  const js = readFileSync(resolve(dir, 'semaprax.js'), 'utf8');
  const result = { wasm: hash(wasm), loader: hash(js) };
  for (const mode of ['original', 'counted', 'host']) {
    let source = js;
    if (mode !== 'original') {
      // Preserve the module arena for 'counted'. The separate host control
      // follows the existing wasm_map_collections_v2 fallback probe.
      if (mode === 'host') source = edit(source, /\n *texts\.open\(wasmInstance, [^\n]*/, '');
      const at = 'const collectionAt = (map, rank) => {';
      const drop = 'const collectionDrop = token => {';
      const end = 'collections.delete(token);';
      source = edit(source, at, at + ' reads++;');
      source = edit(source, drop, drop + ' const start = reads;');
      source = edit(source, end, end + ' drops.push({size: map.size, lookups: reads - start});');
      source += '\nlet reads = 0; export const drops = [];\n';
    }
    const loader = await import('data:text/javascript;base64,' + Buffer.from(source).toString('base64'));
    const { instance } = await loader.instantiateBytes(wasm);
    const value = instance.exports.semaprax_main();
    assert.equal(value, 100000n);
    result[mode] = { value: String(value), drops: loader.drops };
  }
  return result;
}

const base = await measure(before), candidate = await measure(after);
assert.equal(base.wasm, candidate.wasm);
for (const mode of ['counted', 'host']) {
  const sizes = base[mode].drops.map(row => row.size);
  if (mode === 'host') assert.deepEqual(sizes, [50000, 50000]);
  assert.deepEqual(base[mode].drops.map(row => row.lookups), sizes);
  assert.deepEqual(candidate[mode].drops, sizes.map(size => ({ size, lookups: 0 })));
}
console.log(JSON.stringify({ node: process.version, base, candidate }, null, 2));
