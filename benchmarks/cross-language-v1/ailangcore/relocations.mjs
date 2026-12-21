// Count affected ranks at the old splice and actual moves in the new host.
import { readFileSync } from 'node:fs';
import { instantiateBytes } from './web/semaprax.js';

const wasm = readFileSync('web/app.wasm');
const js = readFileSync('web/semaprax.js', 'utf8');
const mode = process.argv[2];
const plain = (await instantiateBytes(wasm)).instance.exports.semaprax_main();
const bind = 'const collectionChecked = (op, kind, token, keyWord, valueWord, offset) => {';
const compare = 'const collectionOrder = (tag, a, b) => {';
const splice = 'map.entries.splice(position.index, 0, entry);';
const move = 'const collectionShift = (map, to, from, count) => {';
const grow = 'const collectionGrow = map => {';
const marker = mode === 'before' ? splice : move;
if (!['before', 'after'].includes(mode) || js.includes(mode === 'before' ? move : splice)) {
  throw Error('unexpected representation');
}
for (const name of [bind, compare, marker, ...(mode === 'after' ? [grow] : [])]) {
  if (js.split(name).length !== 2) throw Error('missing or ambiguous probe point');
}
const measured = `
export const work = {writes:0, reads:0, comparisons:0, shifts:0, growth:0};
` + js.replace(grow, `${grow} if (map.order !== null) work.growth += map.size;`).replace(bind, `${bind}
  if (op === 2) work.writes++;
  if (op === 5) work.reads++;
`).replace(compare, `${compare} work.comparisons++;`).replace(marker,
  mode === 'before'
    ? `work.shifts += map.entries.length - position.index; ${splice}`
    : `${move} work.shifts += count;`);
const mod = await import('data:text/javascript;base64,' + Buffer.from(measured).toString('base64'));
const observed = (await mod.instantiateBytes(wasm)).instance.exports.semaprax_main();
if (typeof plain !== 'bigint' || plain !== observed) throw Error('instrumentation changed result');
console.log(JSON.stringify({ value: plain.toString(), ...mod.work }));
