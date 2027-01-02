// Run one web package once: node wasm.mjs <package> <program arguments...>
// With SPX_COUNT_FILE set (untimed runs only) it also writes the number of
// vector allocations requested from the host and the final linear memory size.
import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

const web = path.resolve(process.argv[2]);
const countFile = process.env.SPX_COUNT_FILE;
let hostVectors = 0;
if (countFile) {
  const instantiate = WebAssembly.instantiate;
  WebAssembly.instantiate = (source, imports, ...rest) => {
    const counted = {};
    for (const [space, members] of Object.entries(imports ?? {})) {
      counted[space] = { ...members };
      for (const [name, member] of Object.entries(members)) {
        if (/^spx_vec_(with_capacity|reserve_exact)/.test(name) && typeof member === "function") {
          counted[space][name] = (...args) => { hostVectors += 1; return member(...args); };
        }
      }
    }
    return instantiate.call(WebAssembly, source, counted, ...rest);
  };
}

const { instantiateBytes, semanticStatus } = await import(pathToFileURL(path.join(web, "semaprax.js")));
const bytes = fs.readFileSync(path.join(web, "app.wasm"));
const { instance, output } = await instantiateBytes(bytes, { args: process.argv.slice(3) });
try {
  const code = Number(instance.exports.semaprax_main());
  process.stdout.write(Buffer.from(output().stdout));
  process.exitCode = code;
  if (countFile) {
    const memory = Object.values(instance.exports).find((item) => item instanceof WebAssembly.Memory);
    fs.writeFileSync(countFile, `${hostVectors} ${memory ? memory.buffer.byteLength : -1}\n`, { flag: "wx" });
  }
} catch (error) {
  const status = semanticStatus(error);
  if (status === null) throw error;
  console.error(`${status.domain_id}/${status.code}`);
  process.exitCode = 1;
}
