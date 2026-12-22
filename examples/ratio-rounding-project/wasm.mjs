// Only load the fresh compiler output created by verify.py in private scratch.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const { ids, rows } = JSON.parse(readFileSync(0, "utf8"));
const web = process.argv[2];
const bindings = await import(pathToFileURL(join(web, "semaprax.bindings.js")));
assert.deepEqual(bindings.exportIds, ids);
const runtime = await bindings.instantiateBytes(readFileSync(join(web, "app.wasm")));
for (const row of rows) {
  const [n, d, ...values] = row.map(BigInt);
  for (const [i, id] of ids.entries()) {
    const expected = values.length
      ? { ok: true, value: values[i] }
      : { ok: false, status: { schema: "semaprax.status.v1", domain_id: "semaprax.contract.v1", code: 1 } };
    assert.deepEqual(runtime.call(id, n, d), expected, [id, n, d].join(" "));
  }
}
