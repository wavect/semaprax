// Run one web package built from a source file and print `main`'s value.
import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

const web = path.resolve(process.argv[2]);
const { instantiateBytes } = await import(pathToFileURL(path.join(web, "semaprax.js")));
const { instance } = await instantiateBytes(fs.readFileSync(path.join(web, "app.wasm")));
console.log(instance.exports.semaprax_main().toString());
