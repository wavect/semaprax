// Run with the generated links.spx directory. Compare bytes from the same
// server and snapshot, retaining exact signed 64-bit JSON integer spellings.
import assert from "node:assert/strict";
import { resolve } from "node:path";
import { start, stop } from "./tests/fixture.mjs";

assert.equal(process.argv.length, 3);
const parent = "9007199254740992";
const node = Array.from({ length: 1000 }, (_, i) => ({
  id: String(BigInt(parent) + BigInt(999 - i)), node_id: parent, weight: "10",
}));
const fixture = await start(resolve(process.argv[2]), {
  version: 1, rows: { node }, next: { node: String(BigInt(parent) + 1000n) },
});
try {
  const path = "api/node/" + parent + "/links";
  async function get(suffix, status = 200) {
    const response = await fetch(new URL(path + suffix, fixture.baseURL), { redirect: "error" });
    const body = await response.text();
    assert.equal(response.status, status, suffix);
    return body;
  }
  const pairs = node.map(({ id }) => '{"id":' + id + ',"label":"#' + id + '"}');
  const prefix = '[{"entity":"node","field":"node_id",';
  const complete = await get("");
  assert.equal(complete, prefix + '"labels":[' + pairs.join(",") + ']}]');
  const bytes = { all: Buffer.byteLength(complete) };
  for (const limit of [5, 0, 25]) {
    const preview = await get("?limit=" + limit);
    assert.equal(preview, prefix + '"total":1000,"labels":[' + pairs.slice(0, limit).join(",") + ']}]');
    bytes["limit" + limit] = Buffer.byteLength(preview);
  }
  assert.ok(bytes.limit0 < bytes.limit5 && bytes.limit5 < bytes.all);
  for (const query of [
    "extra=1", "limit=5&extra=1", "limit=5&limit=5", "limit=5&", "%6cimit=5", "limit=%35",
    "limit", "limit=", "limit=00", "limit=05", "limit=-1", "limit=+1", "limit=1.0", "limit=26",
    "limit=99999999999999999999", "limit=%", "limit=%FF",
  ]) await get("?" + query, 400);
  assert.equal(await get(""), complete);
  console.log(JSON.stringify({ node: process.version, readable: node.length, bytes }));
} finally {
  await stop(fixture);
}
