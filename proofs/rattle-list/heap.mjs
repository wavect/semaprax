// Test-only copy with the closed module's private heap and memory visible.
import { readFileSync } from 'node:fs';
const raw = readFileSync(process.argv[2]);
const env = {
  spx_add: (a,b) => a+b, spx_sub: (a,b) => a-b, spx_mul: (a,b) => a*b,
  spx_div: (a,b) => a/b, spx_rem: (a,b) => a%b, spx_neg: a => -a,
  spx_contract_fail: () => { throw new Error('contract'); }
};
const mod = new WebAssembly.Instance(new WebAssembly.Module(raw), {env}).exports;
let ok = true, value;
try { value = String(mod.semaprax_main()); } catch { ok = false; }
const end = mod.heap.value, view = new DataView(mod.mem.buffer);
if (end < 65536 || end % 16 || end > view.byteLength) throw new Error('invalid heap');
const cells = (end - 65536) / 16, values = [];
if (ok && cells) {
  let p = end - 16;
  while (p !== 0) {
    if (p < 65536 || p >= end || p % 16 || values.length >= cells) throw new Error('invalid list');
    values.push(String(view.getBigInt64(p,true)));
    p = view.getUint32(p+12,true);
  }
}
console.log(JSON.stringify({ok, value, cells, values}));
