import { readFile } from "node:fs/promises";
import { instantiateBytes } from "./web/semaprax.bindings.js";

const runtime = await instantiateBytes(await readFile("./web/app.wasm"));
for (const id of process.argv.slice(2)) {
  const result = runtime.call(id);
  if (result.ok === true && typeof result.value === "bigint") {
    console.log(id + "|ok|" + result.value);
  } else if (result.ok === false && Number.isInteger(result.status.code)) {
    console.log(id + "|" + result.status.domain_id + "|" + result.status.code);
  } else {
    throw Error("missing scalar result or failure status");
  }
}
