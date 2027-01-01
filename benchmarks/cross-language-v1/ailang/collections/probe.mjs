// Check the original module first. In a private host copy, observe the
// monotone module arena cursor, live map rows and integer comparison calls.
import { readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import assert from 'node:assert/strict';

const url = pathToFileURL(process.argv[2] + '/semaprax.js');
const wasm = readFileSync(new URL('./app.wasm', url));
const run = async host => {
  const {instance} = await host.instantiateBytes(wasm);
  assert.equal(instance.exports.semaprax_main(), 0n);
};
await run(await import(url));
let code = readFileSync(url, 'utf8');
function after(marker, insert) {
  assert.equal(code.split(marker).length, 2, marker);
  code = code.replace(marker, marker + insert);
}
after('const collectionOrder = (tag, a, b) => {', ' ++comparisons;');
after('store(VEC_KNOWN, 1);', `
  const start = load(BUMP);
  arena = () => load(BUMP) - start;`);
after('spx_vec_with_capacity_v2: (tag, capacity) => {', ' ++fallbacks;');
after('map.textBytes += delta;', `
  if (!position.found) ++rows;
  peakRows = Math.max(peakRows, rows);`);
after('collections.delete(token);', ' rows -= map.size;');
code = 'export let arena, comparisons=0, rows=0, peakRows=0, fallbacks=0;\n' + code;
const host = await import('data:text/javascript;base64,' + Buffer.from(code).toString('base64'));
await run(host);
assert.equal(host.rows, 0);
assert.equal(host.fallbacks, 0);
assert.ok(host.arena() > 0);
console.log(host.arena(), host.peakRows, host.comparisons);
