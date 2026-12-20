// Closed Core Wasm runner for bench.py: node wasm_runner.mjs <app.wasm> <repetitions>
// Supplies only the scalar host imports the existing Core Wasm list gate uses and
// refuses any other import. Prints one JSON line. Each root call resets the heap.
import { readFileSync } from 'node:fs';

const [wasmPath, repsText] = process.argv.slice(2);
const reps = Number(repsText);
const report = (value) => { console.log(JSON.stringify(value)); process.exit(0); };
const module = new WebAssembly.Module(readFileSync(wasmPath));
const allowed = new Set(['spx_add', 'spx_sub', 'spx_mul', 'spx_div', 'spx_rem', 'spx_neg', 'spx_contract_fail']);
const unexpected = WebAssembly.Module.imports(module)
  .filter((entry) => entry.module !== 'env' || entry.kind !== 'function' || !allowed.has(entry.name))
  .map((entry) => `${entry.module}.${entry.name}:${entry.kind}`);
if (unexpected.length) report({ status: 'unadmitted_imports', imports: unexpected });

let contractCode = null;
const env = {
  spx_add: (a, b) => a + b,
  spx_sub: (a, b) => a - b,
  spx_mul: (a, b) => a * b,
  spx_div: (a, b) => a / b,
  spx_rem: (a, b) => a % b,
  spx_neg: (a) => -a,
  spx_contract_fail: (code) => { contractCode = Number(code); throw new Error(`spx_contract_fail ${code}`); },
};
const exports = new WebAssembly.Instance(module, { env }).exports;
if (typeof exports.semaprax_main !== 'function') report({ status: 'missing_entry' });
const flag = exports.spx_call_depth_exceeded instanceof WebAssembly.Global ? exports.spx_call_depth_exceeded : null;
const memory = Object.values(exports).find((value) => value instanceof WebAssembly.Memory) ?? null;
const memoryBytes = () => (memory ? memory.buffer.byteLength : null);
const values = [];
const elapsed = [];
for (let i = 0; i < reps; i += 1) {
  const start = process.hrtime.bigint();
  let value;
  try {
    value = exports.semaprax_main();
  } catch (error) {
    const depth = flag !== null && Number(flag.value) !== 0;
    report({
      status: depth ? 'call_depth_exceeded' : contractCode !== null ? 'contract_fail' : 'trap',
      code: contractCode,
      message: String(error && error.message).slice(0, 200),
      memory_bytes: memoryBytes(),
      depth_flag_exported: flag !== null,
    });
  }
  const end = process.hrtime.bigint();
  if (flag !== null && Number(flag.value) !== 0) {
    report({ status: 'call_depth_exceeded', memory_bytes: memoryBytes(), depth_flag_exported: true });
  }
  values.push(String(value));
  elapsed.push(Number(end - start));
}
report({ status: 'returned', values, elapsed_ns: elapsed, memory_bytes: memoryBytes(), depth_flag_exported: flag !== null });
