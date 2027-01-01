// This process has no transport. Only the trusted build directory is imported.
import { readFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const dir = resolve(process.argv[2]);
const bindings = await import(pathToFileURL(join(dir, "semaprax.bindings.js")));
const policy = await bindings.instantiate(new Uint8Array(await readFile(join(dir, "app.wasm"))));
const chunks = [];
for await (const chunk of process.stdin) chunks.push(chunk);
const [id, left, right] = JSON.parse(Buffer.concat(chunks).toString("utf8"));
if (id !== "web.authorize" && id !== "web.publish") throw new Error("unknown decision");
const bytes = value => new Uint8Array(Buffer.from(value, "base64"));
process.stdout.write(policy.call(id, bytes(left), bytes(right)) === 1n ? "1" : "0");
