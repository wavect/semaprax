import { readFileSync } from 'node:fs';
const bytes = readFileSync('app.wasm');
const calls = JSON.parse(readFileSync('inputs.json', 'utf8'));
const fail = () => { throw Error('unexpected host import'); };
const env = {spx_add: fail, spx_sub: fail, spx_mul: fail, spx_div: fail,
             spx_rem: fail, spx_neg: fail, spx_contract_fail: fail};
const module = new WebAssembly.Module(bytes);
const instance = new WebAssembly.Instance(module, {env});
const f = instance.exports.spx_scalar_6170702e73656c656374;
if (typeof f !== 'function') throw Error('missing export');
const output = calls.map(([a,b]) => {
  const value = f(BigInt(a), BigInt(b));
  if (typeof value !== 'bigint') throw Error('unexpected result type');
  return value.toString();
});
process.stdout.write(JSON.stringify(output) + '\n');
