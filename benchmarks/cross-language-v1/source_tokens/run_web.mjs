// Run one generated Web package: node run_web.mjs <package directory> <main id>.
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

const [directory, entry] = process.argv.slice(2);
const module = await import(pathToFileURL(`${directory}/semaprax.js`));
const bytes = new Uint8Array(readFileSync(`${directory}/app.wasm`));
const value = module.instantiateBytes
  ? (await module.instantiateBytes(bytes)).instance.exports.semaprax_main()
  : (await module.instantiate(bytes)).call(entry).value;
if (typeof value !== "bigint") throw new Error("expected one i64");
console.log(value.toString());
