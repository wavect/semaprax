// Compare the original per-parent algorithm and the batched algorithm
// on generated TeamDesk projections. No server, filesystem writes or network.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { performance } from "node:perf_hooks";

const [current, original = current] = process.argv.slice(2);
assert.ok(current, "pass the new TeamDesk directory and optionally the original directory");
const file = (root, name) => pathToFileURL(resolve(root, name));
assert.deepEqual(readFileSync(file(current, "schema.js")), readFileSync(file(original, "schema.js")));

const projects = Array.from({ length: 64 }, (_, i) => ({
  id: BigInt(i + 1), team_id: 1n, customer_id: 1n, name: "Project " + i, code: "P" + i,
  status: "Planned", budget: 50, start_day: 1n, due_day: 10n,
}));
const children = (n, fields) => {
  const rows = new Map();
  for (let i = 0; i < n; i++) {
    const id = BigInt(i + 1), project_id = projects[i % projects.length].id;
    rows.set(id, { id, project_id, ...fields(i) });
  }
  return rows;
};
const tables = {
  task: children(4096, (i) => ({
    member_id: 1n, milestone_id: 1n, sprint_id: 1n, title: "Test", details: "",
    status: i % 3 ? "Todo" : "Done", priority: "Medium", estimate: 10n, spent: BigInt(i % 11),
  })),
  expense: children(512, (i) => ({
    member_id: 1n, vendor_id: 1n, description: "Test", amount: i % 12 + 0.25, day: 1n, state: "Draft",
  })),
};

async function renderer(root, batch) {
  const rt = await import(file(root, "runtime.js"));
  const { entities } = await import(file(root, "schema.js"));
  const schema = new Map(entities.map((e) => [e.path, e]));
  const project = schema.get("project");
  const kids = (path) => ({ ent: schema.get(path), rows: tables[path].values() });
  function run(get = kids) {
    const rows = batch ? rt.withCollectionRollups(project, projects, get)
      : projects.map((row) => rt.withRollups(project, row, get));
    return "[" + rows.map((row) => rt.toJSON(project, row, { computed: true })).join(",") + "]";
  }
  const visits = { task: 0, expense: 0 };
  const counted = run((path) => ({
    ent: schema.get(path),
    rows: (function* () {
      for (const row of tables[path].values()) { visits[path]++; yield row; }
    })(),
  }));
  return { run, visits, counted, samples: [] };
}

const before = await renderer(original, false), after = await renderer(current, true);
assert.equal(before.counted, after.counted);
assert.deepEqual(before.visits, { task: 64 * 3 * 4096, expense: 64 * 512 });
assert.deepEqual(after.visits, { task: 4096, expense: 512 });
for (let i = 0; i < 10; i++) {
  for (const side of i % 2 ? [after, before] : [before, after]) {
    const start = performance.now();
    const json = side.run();
    const elapsed = performance.now() - start;
    assert.equal(json, before.counted);
    if (i >= 3) side.samples.push(Number(elapsed.toFixed(3)));
  }
}
const report = ({ visits, samples }) => ({
  visits, samplesMs: samples, medianMs: [...samples].sort((a, b) => a - b)[3],
});
console.log(JSON.stringify({ node: process.version, arch: process.arch, platform: process.platform,
  projects: projects.length, bytes: Buffer.byteLength(before.counted),
  before: report(before), after: report(after) }, null, 2));
