import assert from "node:assert/strict";
import { corpus, load, localDesk } from "./search.mjs";
import { SearchIndex } from "./index.mjs";
import { fit } from "./model.mjs";

const runtime = await load(process.argv[2]);
const namespace = "team";
const revision = "fixture-v1";
const scope = { namespace, revision };
const unit = (n, value = 1) => Array.from({ length: 32 }, (_, i) => i === n ? value : 0);
const vector = unit(0);
const query = { ...scope, text: "prompt", vector, k: 3, scan: 64 };
const row = { ...scope, text: "secret", id: "b", vector };
const index = new SearchIndex(runtime, namespace, revision);
const ids = request => index.search(request).hits.map(hit => hit.id);
assert.deepEqual(ids(query), []);
index.upsert(row);
index.upsert({ ...row, id: "a" });
index.upsert({ ...row, id: "c", vector: unit(1) });
index.upsert({ ...row, id: "d", vector: unit(0, -1) });
assert.deepEqual(ids(query), ["a", "b", "c"]);
const short = { ...query, scan: 2 };
assert.equal(index.search(short).truncated, true);
const proof = index.receipt(short);
assert.ok(!/secret|prompt/.test(JSON.stringify(proof)));
assert.deepEqual(index.replay(short, JSON.parse(JSON.stringify(proof))), index.search(short));
assert.throws(() => index.replay({ ...short, k: 1 }, proof));
assert.throws(() => index.replay(short, { ...proof, revision: "wrong" }));
index.upsert({ ...row, id: "d", text: "changed outside the scan" });
assert.throws(() => index.replay(short, proof));
assert.throws(() => index.remove("elsewhere", "a"));
assert.equal(index.remove(namespace, "a"), true);
assert.equal(index.remove(namespace, "a"), false);
index.upsert({ ...row, vector: unit(1) });
assert.deepEqual(ids(query), ["d", "b", "c"]);
const independent = new SearchIndex(runtime, "elsewhere", revision);
assert.deepEqual(independent.search({ ...query, namespace: "elsewhere" }).hits, []);
for (const patch of [
  { namespace: "elsewhere" }, { revision: "stale" }, { vector: undefined },
  { vector: unit(0, NaN) }, { vector: unit(0, Infinity) }, { vector: unit(0, 0) },
  { vector: [1] }, { text: "é".repeat(1025) }, { vector: new Array(32) },
]) {
  assert.throws(() => index.upsert({ ...row, ...patch }));
  assert.throws(() => index.search({ ...query, ...patch }));
}
for (const patch of [{ scan: 0 }, { scan: 65 }, { k: 0 }, { k: 4 }]) {
  assert.throws(() => index.search({ ...query, ...patch }));
}
assert.throws(() => index.search(query, AbortSignal.abort()), { name: "AbortError" });
const controller = new AbortController();
const provider = { dimension: 32, revision, embed() { controller.abort(); return vector; } };
const cancellable = new SearchIndex(runtime, namespace, revision, provider);
assert.throws(() => cancellable.upsert({ ...row, vector: undefined }, controller.signal),
  { name: "AbortError" });
assert.equal(cancellable.search(query).scanned, 0);
provider.revision = "changed";
assert.throws(() => cancellable.search({ ...query, vector: undefined }));
assert.throws(() => new SearchIndex(runtime, namespace, "changed", { ...provider, dimension: 31 }));

const full = new SearchIndex(runtime, namespace, revision);
for (let i = 0; i < 64; i++) full.upsert({ ...row, id: String(i), vector: unit(i % 32) });
assert.throws(() => full.upsert(row));
assert.deepEqual(full.search(query).hits.map(h => h.id), ["0", "32", "1"]);
assert.equal(full.search(query).scanned, 64);
const input = new Uint8Array(32).fill(129);
for (const length of [1, 31, 33, 2080]) {
  assert.equal(runtime.call("support.rank", input, new Uint8Array(length).fill(129)), -1n);
}
for (const invalid of [0, 128]) {
  assert.equal(runtime.call("support.rank", input, new Uint8Array(32).fill(invalid)), -1n);
}

// The oracle sorts every score independently. Compare both exact integer
// arithmetic and the unquantized local model before rounding to wire bytes.
const rows = await corpus(new URL("./desk.json", import.meta.url));
const desk = localDesk(runtime, rows);
assert.notEqual(fit(["unrelated"]).revision, desk.provider.revision);
const normalize = v => v.map(x => x / Math.hypot(...v));
const embed = text => normalize(desk.provider.embed(text));
const dot = (a, b) => a.reduce((sum, x, i) => sum + x * b[i], 0);
const quant = v => v.map(x => Math.round(x * 127));
const prompts = [];
let matched = 0;
const queries = ["billing invoice", "password reset email", "pending transfer",
  "storage quota attachments", "appointment calendar", "refund order"];
let elapsed = 0;
for (const text of queries) {
  const request = { ...desk.scope, text, k: 3, scan: 64 };
  const start = performance.now();
  const result = desk.index.search(request);
  elapsed += performance.now() - start;
  const receipt = desk.index.receipt(request);
  assert.deepEqual(desk.index.replay(request, receipt), result);
  const target = embed(text);
  const exhaustive = transform => rows.map(({ id, text }) => ({
    id, text, score: dot(transform(target), transform(embed(text))),
  })).sort((a, b) => b.score - a.score || (a.id < b.id ? -1 : 1)).slice(0, 3);
  assert.deepEqual(result.hits, exhaustive(quant));
  const exact = new Set(exhaustive(v => v).map(h => h.id));
  matched += result.hits.filter(h => exact.has(h.id)).length;
  const prompt = docs => [text, ...docs.map(row => row.id + ": " + row.text)].join("\n");
  prompts.push({ full: prompt(rows), retrieved: prompt(result.hits) });
}
console.log(JSON.stringify({ prompts, matched, total: queries.length * 3, elapsedMs: elapsed,
  peakRssBytes: process.resourceUsage().maxRSS * 1024, node: process.version }));
