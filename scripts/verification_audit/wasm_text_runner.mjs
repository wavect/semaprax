// One pure exercise entry. The caller selected the compiler and Node, created
// the private build directory and pinned both files before launching this tool.
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';

const [wasmPath, wasmDigest, runtimePath, runtimeDigest] = process.argv.slice(2);
const digest = bytes => 'sha256:' + createHash('sha256').update(bytes).digest('hex');
const allowed = new Set([
  'spx_add', 'spx_sub', 'spx_mul', 'spx_div', 'spx_rem', 'spx_neg', 'spx_contract_fail',
  'spx_bytes_copy', 'spx_bytes_get', 'spx_bytes_drop', 'spx_bytes_as_slice',
  'spx_string_concat_v1', 'spx_string_from_char_v1', 'spx_string_len_chars_v1',
  'spx_string_from_i64_v1', 'spx_string_from_usize_v1', 'spx_string_starts_with_v1',
  'spx_string_contains_v1',
]);

async function observe() {
  const wasm = readFileSync(wasmPath);
  const runtime = readFileSync(runtimePath);
  if (digest(wasm) !== wasmDigest || digest(runtime) !== runtimeDigest) {
    return { status: 'artifact_drift' };
  }
  const module = new WebAssembly.Module(wasm);
  const imports = WebAssembly.Module.imports(module);
  if (!imports.every(i => i.module === 'env' && i.kind === 'function' && allowed.has(i.name))) {
    return { status: 'unadmitted_imports' };
  }
  // Import the bytes just authenticated, with no second read or package lookup.
  // The trusted compiler's loader verifies its own embedded Wasm digest as well.
  const api = await import('data:text/javascript;base64,' + runtime.toString('base64'));
  const { instance } = await api.instantiateBytes(wasm);
  const entry = instance.exports.semaprax_main;
  if (typeof entry !== 'function') return { status: 'missing_entry' };
  const depth = instance.exports.spx_call_depth_exceeded;
  const memory = Object.values(instance.exports).find(v => v instanceof WebAssembly.Memory);
  const metadata = () => ({
    memory_bytes: memory?.buffer.byteLength ?? null,
    depth_flag_exported: depth instanceof WebAssembly.Global,
  });
  const start = process.hrtime.bigint();
  try {
    const value = entry();
    const elapsed = Number(process.hrtime.bigint() - start);
    if (depth && Number(depth.value) !== 0) return { status: 'call_depth_exceeded' };
    if (typeof value !== 'bigint') return { status: 'wrong_result_type' };
    return { ...metadata(), status: 'returned', values: [String(value)], elapsed_ns: [elapsed] };
  } catch (error) {
    const detail = api.semanticStatus(error);
    if (detail?.domain_id === 'semaprax.contract.v1' && [1, 2].includes(detail.code)) {
      return { ...metadata(), status: 'contract_fail', code: detail.code,
        message: 'spx_contract_fail ' + detail.code };
    }
    if ((depth && Number(depth.value) !== 0) ||
        (detail?.domain_id === 'semaprax.runtime.v1' && detail.code === 1)) {
      return { status: 'call_depth_exceeded' };
    }
    return { status: 'trap' };
  }
}

try {
  console.log(JSON.stringify(await observe()));
} catch {
  // Avoid exposing paths, generated source or host-controlled diagnostics.
  process.exitCode = 2;
}
