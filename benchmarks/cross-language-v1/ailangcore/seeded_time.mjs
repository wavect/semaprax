// Trusted local scalar package. The fresh process path uses the normal binding.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { hrtime } from "node:process";

const now = hrtime.bigint;
const bytes = readFileSync("pkg/app.wasm");
const api = await import(pathToFileURL(resolve("pkg/semaprax.bindings.js")));
const id = "lib.down";
const { probes, samples, batch } = JSON.parse(readFileSync(0, "utf8"));
const [n, base, expected] = probes[0].map(BigInt);

function call(runtime) {
  const result = runtime.call(id, n, base);
  if (result.ok !== true || result.value !== expected) throw Error("wrong checked sum");
  return result.value;
}

function controls(runtime) {
  return probes.map(([x, seed, want]) => {
    const result = runtime.call(id, BigInt(x), BigInt(seed));
    if (typeof want === "string") {
      if (result.ok !== true || result.value !== BigInt(want)) throw Error("wrong sum");
      return result.value.toString();
    }
    const s = result.status;
    if (result.ok !== false || s.schema !== "semaprax.status.v1" ||
        s.domain_id !== want[0] || s.code !== want[1]) throw Error("wrong refusal");
    return [s.domain_id, s.code];
  });
}

// The generated runtime hides its import object. Observe it once outside all
// clocks, forwarding the original arguments unchanged and restoring the API.
async function observeImports() {
  const original = WebAssembly.instantiate;
  let linked;
  WebAssembly.instantiate = (input, imports) => {
    if (linked !== undefined) throw Error("multiple instantiations");
    linked = imports;
    return original(input, imports);
  };
  try {
    call(await api.instantiateBytes(bytes));
  } finally {
    WebAssembly.instantiate = original;
  }
  if (!linked) throw Error("no imports observed");
  return linked;
}

async function study() {
  const runtime = await api.instantiateBytes(bytes);
  const results = controls(runtime);
  const manifest = JSON.parse(readFileSync("pkg/semaprax.scalar-exports.json", "utf8"));
  const [entry] = manifest.scalar_abi.functions;
  if (manifest.scalar_abi.functions.length !== 1 || entry.stable_id !== id ||
      entry.parameters.join() !== "i64,i64" || entry.result !== "i64") throw Error("ABI drift");
  const imports = await observeImports();
  const compile_ns = [], instantiate_ns = [], reused_batch_ns = [];
  // The byte sequence is already known to this process. Engine caches may hit.
  for (let i = -1; i < samples; i++) {
    const start = now();
    const module = await WebAssembly.compile(bytes);
    const compiled = now();
    const instance = await WebAssembly.instantiate(module, imports);
    const linked = now();
    if (instance.exports[entry.wasm_export](n, base) !== expected) throw Error("bad adapter");
    if (i >= 0) {
      compile_ns.push(Number(compiled - start));
      instantiate_ns.push(Number(linked - compiled));
    }
  }
  for (let i = -1; i < samples; i++) {
    const start = now();
    for (let j = 0; j < batch; j++) call(runtime);
    const elapsed = now() - start;
    if (i >= 0) reused_batch_ns.push(Number(elapsed));
  }
  return { results, entry, compile_ns, instantiate_ns, reused_batch_ns,
    node: process.version, v8: process.versions.v8 };
}

if (process.argv[2] === "once") console.log(call(await api.instantiateBytes(bytes)).toString());
else if (process.argv[2] === "study") console.log(JSON.stringify(await study()));
else throw Error("expected once or study");
