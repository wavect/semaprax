// node measure-constraint-writes.mjs BASELINE_SITE CANDIDATE_SITE (Node.js 22+)
// Loopback PUT timings include validation, response transfer, and successful persistence.
import assert from "node:assert/strict";
import { resolve } from "node:path";
import { performance } from "node:perf_hooks";
import { pathToFileURL } from "node:url";
import { start, stop } from "./tests/fixture.mjs";

const dirs = process.argv.slice(2);
assert.equal(dirs.length, 2, "pass baseline and candidate generated site directories");
const count = 1024, warmupPairs = 2, measuredPairs = 6;
for (const dir of dirs) {
  const { entities, account } = await import(pathToFileURL(resolve(dir, "schema.js")));
  assert.equal(account, null);
  assert.deepEqual(entities[0].constraints.map(rule => rule.name), ["constraint_overlap"]);
  assert.deepEqual(entities.map(entity => entity.path), ["booking"]);
  assert.deepEqual(entities[0].fields.map(field => field.name), ["room", "start", "end", "label"]);
}
const booking = Array.from({ length: count }, (_, i) => ({
  id: String(i + 1), room: "1", start: String(3 * i), end: String(3 * i + 2), label: `Booking ${i}`,
}));
const database = { version: 1, rows: { booking }, next: { booking: String(count + 1) } };
const fixtures = [];
try {
  for (const dir of dirs) fixtures.push(await start(resolve(dir), database));
  const servers = [];
  for (const fixture of fixtures) {
    const response = await fetch(new URL("api/session/csrf", fixture.baseURL), { redirect: "error" });
    assert.equal(response.status, 200);
    const cookie = response.headers.get("set-cookie").split(";")[0];
    servers.push({ fixture, headers: { cookie, "x-csrf-token": (await response.json()).token, "content-type": "application/json" } });
  }
  async function sample(server, body) {
    const started = performance.now();
    const response = await fetch(new URL(`api/booking/${count}`, server.fixture.baseURL), {
      method: "PUT", headers: server.headers, body: JSON.stringify(body), redirect: "error", signal: AbortSignal.timeout(10000),
    });
    const bytes = Buffer.from(await response.arrayBuffer());
    return { status: response.status, bytes, ms: Number((performance.now() - started).toFixed(3)) };
  }
  async function measure(kind) {
    const times = { baseline: [], candidate: [] };
    for (let i = -warmupPairs; i < measuredPairs; i++) {
      const valid = { room: 1, start: 3 * (count - 1), end: 3 * (count - 1) + 2, label: `Edited ${i}` };
      const body = kind === "success" ? valid : { ...valid, start: 3 * (count - 2), end: 3 * (count - 2) + 2 };
      const order = i % 2 === 0 ? [0, 1] : [1, 0];
      const results = [];
      for (const index of order) results[index] = await sample(servers[index], body);
      assert.equal(results[0].status, kind === "success" ? 200 : 400);
      assert.equal(results[1].status, results[0].status);
      assert.deepEqual(results[1].bytes, results[0].bytes);
      const payload = JSON.parse(results[0].bytes);
      if (kind === "failure") assert.deepEqual(payload, { errors: [
        { field: "room", message: "Booking: constraint_overlap cross-row constraint failed" },
      ] });
      else assert.deepEqual(payload, { id: count, ...valid });
      if (i >= 0) {
        times.baseline.push(results[0].ms);
        times.candidate.push(results[1].ms);
      }
    }
    return Object.fromEntries(Object.entries(times).map(([side, samplesMs]) => {
      const sorted = [...samplesMs].sort((a, b) => a - b);
      const mid = sorted.length / 2;
      return [side, { samplesMs, medianMs: (sorted[mid - 1] + sorted[mid]) / 2 }];
    }));
  }
  console.log(JSON.stringify({ node: process.version, platform: process.platform, arch: process.arch,
    rows: count, warmupPairs, measuredPairs, alternating: true,
    success: await measure("success"), lateFailure: await measure("failure") }, null, 2));
} finally {
  for (const fixture of fixtures) await stop(fixture);
}
