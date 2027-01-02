// Run one web package once: node wasm.mjs <package> <program arguments...>
import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

const web = path.resolve(process.argv[2]);
const { instantiateBytes, semanticStatus } = await import(pathToFileURL(path.join(web, "semaprax.js")));
const bytes = fs.readFileSync(path.join(web, "app.wasm"));
const { instance, output } = await instantiateBytes(bytes, { args: process.argv.slice(3) });
try {
  const code = Number(instance.exports.semaprax_main());
  process.stdout.write(Buffer.from(output().stdout));
  process.exitCode = code;
} catch (error) {
  const status = semanticStatus(error);
  if (status === null) throw error;
  console.error(`${status.domain_id}/${status.code}`);
  process.exitCode = 1;
}
