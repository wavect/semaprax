// Executed inside the generated package, once per zone count.
import { readFile } from "node:fs/promises";
import { instantiateBytes } from "./semaprax.js";

const bytes = await readFile("./app.wasm");
const results = {};
const rounds = 5;
for (const mode of ["control", "lookup", "roundtrip"]) {
  const { instance } = await instantiateBytes(bytes, {
    args: ["America/New_York", mode, "2024-11-03T01:30:00.007-0500 EST"],
  });
  const calls = mode === "roundtrip" ? 500 : 10000;
  const run = (count) => {
    const start = performance.now();
    for (let i = 0; i < count; i++) {
      const result = instance.exports.semaprax_main();
      if (result !== 0n) throw new Error(`${mode} returned ${result}`);
    }
    return ((performance.now() - start) * 1000) / count;
  };
  run(calls);
  const samples = Array.from({ length: rounds }, () => run(calls));
  const memory = new Set(Object.values(instance.exports).filter(x => x instanceof WebAssembly.Memory));
  results[mode] = {
    calls, us_per_call: samples,
    exported_memory_bytes: [...memory].map(x => x.buffer.byteLength),
    peak_node_rss_kib: process.resourceUsage().maxRSS,
  };
}
console.log(JSON.stringify({ node: process.version, wasm_bytes: bytes.length, results }));
