// node measure-rollup-windows.mjs BASELINE_TEAMDESK_DIR CANDIDATE_TEAMDESK_DIR
// TeamDesk v2 loopback GETs in setup mode, through full response consumption.
import assert from "node:assert/strict";
import { resolve } from "node:path";
import { start, stop } from "./tests/fixture.mjs";

const roots = process.argv.slice(2);
assert.equal(roots.length, 2, "expected baseline and candidate TeamDesk directories");
const count = 10_000, warmupPairs = 4, samplePairs = 12;
const project = Array.from({ length: count }, (_, i) => ({
  id: String(i + 1), team_id: "1", customer_id: "1", name: "Project " + (i + 1),
  code: "P" + (i + 1), status: "Planned", budget: 500, start_day: "1", due_day: "10",
}));

// Shuffle child references independently of parent storage order. Leave eight
// projects empty and give eight two expenses. Repeated amounts exercise ties.
const ids = project.map(row => row.id);
let seed = 3590;
for (let i = ids.length - 1; i > 0; i--) {
  seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
  const j = Math.floor(seed / 2 ** 32 * (i + 1));
  [ids[i], ids[j]] = [ids[j], ids[i]];
}
const expense = ids.map((id, i) => ({
  id: String(i + 1), project_id: i < 8 ? ids[i + 8] : id, vendor_id: "1", member_id: "1",
  description: "Materials", amount: i % 1000 + 0.25, day: "1", state: "Draft",
}));
// Seed all references in one legacy database. No password records, login
// derivations or per-row writes are needed for the loopback setup fixture.
const rows = {
  team: [{ id: "1", name: "Team", description: "Local comparison" }],
  member: [{ id: "1", team_id: "1", name: "Owner", email: "owner@example.test", role: "Admin", active: true }],
  customer: [{ id: "1", company: "Example", contact: "Owner", email: "buyer@example.test", phone: "555", tier: "Free", seats: "3" }],
  vendor: [{ id: "1", name: "Supplier", email: "supplier@example.test" }],
  project, expense,
};
const next = Object.fromEntries(Object.entries(rows).map(([name, list]) => [name, String(list.length + 1)]));
const database = { version: 1, rows, next };

const totals = new Map(project.map(row => [row.id, 0]));
for (const child of expense) totals.set(child.project_id, totals.get(child.project_id) + child.amount);
function expected(page, dir) {
  const sign = dir === "asc" ? 1 : -1;
  return [...project].sort((a, b) => sign * (totals.get(a.id) - totals.get(b.id)))
    .slice((page - 1) * 25, page * 25).map(row => [Number(row.id), totals.get(row.id)]);
}

async function read(url) {
  const before = performance.now();
  const response = await fetch(url, { redirect: "error" });
  const body = await response.arrayBuffer();
  const ms = performance.now() - before;
  assert.equal(response.status, 200, url);
  return { body: Buffer.from(body), ms };
}

function summarize(samplesMs) {
  const sorted = [...samplesMs].sort((a, b) => a - b);
  const mid = sorted.length / 2;
  return { samplesMs, medianMs: (sorted[mid - 1] + sorted[mid]) / 2 };
}

async function measure(servers, page, dir) {
  const path = `api/project/window?page=${page}&sort=expenses&dir=${dir}`;
  const urls = servers.map(server => server.baseURL + path);
  const samples = [[], []], order = expected(page, dir);
  let bytes;
  for (let pair = 0; pair < warmupPairs + samplePairs; pair++) {
    const results = [];
    for (const index of pair % 2 ? [1, 0] : [0, 1]) {
      results[index] = await read(urls[index]);
      if (pair >= warmupPairs) samples[index].push(results[index].ms);
    }
    const body = results[0].body;
    assert.ok(body.equals(results[1].body), path + " response bytes differ");
    const window = JSON.parse(body.toString("utf8"));
    assert.equal(window.page, page);
    assert.equal(window.total, count);
    assert.deepEqual(window.rows.map(row => [row.id, row.expenses]), order);
    bytes = body.length;
  }
  return { path, bytes, baseline: summarize(samples[0]), candidate: summarize(samples[1]) };
}

const servers = [];
try {
  for (const root of roots) servers.push(await start(resolve(root), database));
  const results = [
    await measure(servers, 1, "asc"),
    await measure(servers, 4, "asc"),
    await measure(servers, 1, "desc"),
  ];
  console.log(JSON.stringify({ node: process.version, roots, count, expenses: expense.length,
    warmupPairs, samplePairs, results }, null, 2));
} finally {
  for (const server of servers) await stop(server);
}
