import { readFile } from "node:fs/promises";
import { performance } from "node:perf_hooks";
import { pathToFileURL } from "node:url";

const dir = process.argv[2];
const { instantiateBytes } = await import(pathToFileURL(dir + "/semaprax.js"));
const bytes = await readFile(dir + "/app.wasm");
const begin = performance.now();
const { instance } = await instantiateBytes(bytes);
const ready = performance.now();
const run = instance.exports.semaprax_main;
const units = run();
const end = performance.now();
if (units <= 0n) throw Error("span check or search failed");
function checked() {
  if (run() !== units) throw Error("different result on reuse");
}
checked();
const samples = [];
for (let i = 0; i < 3; i++) {
  const start = performance.now();
  for (let j = 0; j < 4; j++) checked();
  samples.push(performance.now() - start);
}
console.log(JSON.stringify({ work: Number(units), instantiate_ms: ready - begin,
  first_ms: end - ready, four_calls_ms: samples }));
