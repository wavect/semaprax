// Private Core Wasm runner for the authenticated literal fixture.
import { readFileSync } from 'node:fs';

const module = new WebAssembly.Module(readFileSync('entry.wasm'));
const checked = value => {
  if (BigInt.asIntN(64, value) !== value) throw Error('i64 overflow');
  return value;
};
function forbidden() { throw Error('unexpected contract failure or owning byte operation'); }
function read(carrier) {
  const word = BigInt.asUintN(64, carrier);
  const start = Number(word >> 32n);
  const size = Number(word & 0xffffffffn);
  if (start < 196608 || start + size > 262144) throw Error('outside literal pool');
  return memory.subarray(start, start + size);
}
const instance = new WebAssembly.Instance(module, {env: {
  spx_add: (a, b) => checked(a + b),
  spx_sub: (a, b) => checked(a - b),
  spx_mul: (a, b) => checked(a * b),
  spx_neg: a => checked(-a),
  spx_div: (a, b) => checked(a / b),
  spx_rem: (a, b) => { checked(a / b); return a % b; },
  spx_contract_fail: forbidden,
  spx_bytes_copy: forbidden,
  spx_bytes_drop: forbidden,
  spx_bytes_as_slice: carrier => { read(carrier); return carrier; },
  spx_bytes_get: (carrier, index) => {
    const bytes = read(carrier);
    return index < 0n || index >= BigInt(bytes.length) ? -1 : bytes[Number(index)];
  },
}});
const memory = new Uint8Array(instance.exports.__spx_byte_memory.buffer);
if (memory.length !== 262144) throw Error('unexpected static layout');
const before = memory.slice(196608);
const result = instance.exports.semaprax_main();
if (typeof result !== 'bigint' || !before.every((b, i) => memory[196608+i] === b)) {
  throw Error('invalid result or modified literal pool');
}
console.log(result.toString());
