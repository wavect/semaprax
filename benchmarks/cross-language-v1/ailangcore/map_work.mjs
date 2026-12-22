// Measure comparisons in a private copy and run the original host as a control.
import { readFileSync } from 'node:fs';
import { instantiateBytes } from './web/semaprax.js';

const wasm = readFileSync('web/app.wasm');
const js = readFileSync('web/semaprax.js', 'utf8');
const builds = Number(process.argv[2]);
if (!Number.isSafeInteger(builds) || builds < 1 || builds > 65536) throw Error('size');
const plain = (await instantiateBytes(wasm)).instance.exports.semaprax_main();
const bind = 'const collectionChecked = (op, kind, token, keyWord, valueWord, offset) => {';
const compare = 'const collectionOrder = (tag, a, b) => {';
for (const marker of [bind, compare]) {
  if (js.split(marker).length !== 2) throw Error('unrecognized host');
}
const measured = `
export const work = {build:0,replace:0,get:0};
let writes=0, reads=0, active=null;
export function checkCalls() {
  if (writes !== ${builds}+1 || reads !== 2) throw Error('operation count');
}
` + js.replace(bind, `${bind}
  if (op === 2) active = ++writes <= ${builds} ? 'build' : 'replace';
  else if (op === 5) { ++reads; active='get'; }
  else active=null;
`).replace(compare, `${compare}
  if (!active) throw Error('unexpected comparison');
  ++work[active];
`);
const probe = await import('data:text/javascript;base64,' + Buffer.from(measured).toString('base64'));
const observed = (await probe.instantiateBytes(wasm)).instance.exports.semaprax_main();
probe.checkCalls();
if (typeof plain !== 'bigint' || plain !== observed) throw Error('probe changed result');
console.log(JSON.stringify({ value: plain.toString(), ...probe.work }));
