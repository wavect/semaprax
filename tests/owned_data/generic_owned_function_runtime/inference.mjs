import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { instantiateBytes, semanticStatus } from "./semaprax.js";

const [outcome, count] = process.argv.slice(2);
assert.ok(outcome === "success" || outcome === "failure");
const bytes = await readFile("./app.wasm");
const instantiate = WebAssembly.instantiate;
let copies = 0;
let links = 0;
let instance;
try {
  WebAssembly.instantiate = (module, imports) => {
    const copy = imports.env.spx_bytes_copy;
    assert.equal(typeof copy, "function");
    ++links;
    const env = {
      ...imports.env,
      spx_bytes_copy(...args) {
        ++copies;
        return copy(...args);
      },
    };
    return instantiate(module, { ...imports, env });
  };
  ({ instance } = await instantiateBytes(bytes, { maxOwnedByteEntries: 1 }));
} finally {
  WebAssembly.instantiate = instantiate;
}
assert.equal(links, 1);
for (let i = 0; i < 4; ++i) {
  copies = 0;
  if (outcome === "success") {
    assert.equal(instance.exports.semaprax_main(), 8n);
  } else {
    assert.throws(() => instance.exports.semaprax_main(), error => {
      const status = semanticStatus(error);
      return status?.domain_id === "semaprax.contract.v1" && status.code === 1;
    });
  }
  assert.equal(copies, Number(count), "constructor evaluation count");
}
