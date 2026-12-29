// node measure-windows.mjs BASELINE_WORKBOARD_DIR CANDIDATE_WORKBOARD_DIR
// node measure-windows.mjs --computed BASELINE_REPAIRS_DIR CANDIDATE_REPAIRS_DIR
// Loopback GET through body consumption. Setup mode, no concurrent requests.
import assert from "node:assert/strict";
import { resolve } from "node:path";
import { start, stop } from "./tests/fixture.mjs";

const roots = process.argv.slice(2);
const computed = roots[0] === "--computed";
if (computed) roots.shift();
assert.equal(roots.length, 2, `expected baseline and candidate ${computed ? "Repairs" : "Workboard"} directories`);
const count = 10_000, warmupPairs = 4, samplePairs = 12;

function shuffled(seed) {
  const values = Array.from({ length: count }, (_, i) => i + 1);
  for (let i = count - 1; i > 0; i--) {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    const j = Math.floor(seed / 2 ** 32 * (i + 1));
    [values[i], values[j]] = [values[j], values[i]];
  }
  return values;
}

function workboard() {
  const task = shuffled(3495).map((value, i) => ({
    id: String(i + 1), title: "Task " + (i + 1), points: String(value), stage: "Open", review: "Open",
  }));
  return { version: 1, rows: { task }, next: { task: String(count + 1) } };
}

function repairs() {
  const spent = shuffled(3580);
  const repair = shuffled(3495).map((value, i) => ({
    id: String(i + 1), item: "Bike " + (i + 1), customer_id: "1", technician_id: "1",
    notes: "check brakes", estimated: String(value), spent: String(spent[i]), stage: "Open",
  }));
  const rows = { repair, technician: [{ id: "1", name: "Lee" }], customer: [{ id: "1", name: "Jordan" }] };
  return { version: 1, rows, next: { repair: String(count + 1), technician: "2", customer: "2" } };
}

const database = computed ? repairs() : workboard();

async function read(url) {
  const before = performance.now();
  const response = await fetch(url);
  const body = await response.text();
  const ms = performance.now() - before;
  assert.equal(response.status, 200, url);
  return { body, ms };
}

function summarize(samplesMs) {
  const sorted = [...samplesMs].sort((a, b) => a - b);
  const mid = sorted.length / 2;
  return { samplesMs, medianMs: (sorted[mid - 1] + sorted[mid]) / 2 };
}

async function measure(servers, page, sort, dir) {
  const path = `api/${computed ? "repair" : "task"}/window?page=${page}&sort=${sort}&dir=${dir}`;
  const urls = servers.map(server => server.baseURL + path);
  const samples = [[], []];
  let bytes;
  for (let pair = 0; pair < warmupPairs + samplePairs; pair++) {
    const results = computed ? [
    await measure(servers, 1, "remaining", "asc"),
    await measure(servers, 4, "remaining", "asc"),
    await measure(servers, 1, "remaining", "desc"),
  ] : [];
    for (const index of pair % 2 ? [1, 0] : [0, 1]) {
      results[index] = await read(urls[index]);
      if (pair >= warmupPairs) samples[index].push(results[index].ms);
    }
    assert.equal(results[1].body, results[0].body, path);
    if (pair === 0) {
      const window = JSON.parse(results[0].body);
      assert.equal(window.page, page);
      assert.equal(window.total, count);
      assert.equal(window.rows.length, 25);
      if (computed) {
        // Independent stable order for Hours left, including negative values and ties.
        const remaining = row => Number(row.estimated) - Number(row.spent);
        const direction = dir === "asc" ? 1 : -1;
        const expected = [...database.rows.repair]
          .sort((a, b) => direction * (remaining(a) - remaining(b)))
          .slice((page - 1) * 25, page * 25);
        assert.deepEqual(window.rows.map(row => Number(row.id)), expected.map(row => Number(row.id)));
      }
      bytes = Buffer.byteLength(results[0].body);
    }
  }
  return { path, bytes, baseline: summarize(samples[0]), candidate: summarize(samples[1]) };
}

const servers = [];
try {
  for (const root of roots) servers.push(await start(resolve(root), database));
  const results = computed ? [
    await measure(servers, 1, "remaining", "asc"),
    await measure(servers, 4, "remaining", "asc"),
    await measure(servers, 1, "remaining", "desc"),
  ] : [
    await measure(servers, 1, "points", "asc"),
    await measure(servers, 4, "points", "asc"),
    await measure(servers, 1, "id", "asc"),
    // With ascending storage, each later row displaces a retained row.
    await measure(servers, 1, "id", "desc"),
  ];
  console.log(JSON.stringify({ node: process.version, roots, count, warmupPairs, samplePairs, results }, null, 2));
} finally {
  for (const server of servers) await stop(server);
}
