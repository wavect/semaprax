// node measure-stored-keys.mjs BEFORE_WORKBOARD AFTER_WORKBOARD (Node.js 22+)
// Measures only synchronous loadState, excluding disk IO and recovery export.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { performance } from "node:perf_hooks";
import { pathToFileURL } from "node:url";

const dirs = process.argv.slice(2);
assert.equal(dirs.length, 2, "pass generated Workboard directories in before, after order");
const count = 2048, warmupPairs = 2, measuredPairs = 5;
const describe = bytes => ({
  bytes: Buffer.byteLength(bytes),
  sha256: createHash("sha256").update(bytes).digest("hex"),
});

async function application(dir) {
  const file = name => pathToFileURL(resolve(dir, name));
  const files = Object.fromEntries(["schema.js", "state.mjs", "runtime.js"].map(name =>
    [name, describe(readFileSync(file(name)))]));
  const { entities, enums, account } = await import(file("schema.js"));
  const { loadState, stateSchema } = await import(file("state.mjs"));
  const { keysOf } = await import(file("runtime.js"));
  assert.deepEqual(entities.map(e => e.path).sort(), ["member", "task"]);
  assert.equal(account.entity, "member");
  assert.equal(account.login, "email");
  for (const ent of entities) {
    assert.equal(ent.keys?.length ?? 0, 0);
    assert.deepEqual(keysOf(ent, account).map(k => k.fields), ent.path === "member" ? [["email"]] : []);
  }
  const empty = () => new Map(entities.map(ent => [ent.path, { ent, rows: new Map(), next: 1n }]));
  return { files, schema: stateSchema(entities, enums), empty, loadState, enums, account };
}

const before = await application(dirs[0]), after = await application(dirs[1]);
assert.deepEqual(before.files["schema.js"], after.files["schema.js"]);
assert.deepEqual(before.schema, after.schema);

function fixture(path, duplicate = false) {
  const rows = {}, next = {}, expected = [];
  for (const ent of before.schema.entities) {
    const name = ent.path;
    next[name] = name === path ? String(count + 17) : "1";
    rows[name] = [];
    const entries = [];
    expected.push([name, BigInt(next[name]), entries]);
    if (name !== path) continue;
    for (let i = 0; i < count; i++) {
      // Permute the IDs so sorting instead of retaining stored order fails.
      const id = BigInt((i * 37) % count + 1);
      const fields = path === "member"
        ? { email: `worker${duplicate && i === count - 1 ? 0 : i}@example.test`, active: true, viewer: i % 2 === 0 }
        : { title: "Work " + i, points: BigInt(i), stage: "Open", review: "Open" };
      entries.push([id, Object.assign(Object.create(null), { id, ...fields })]);
      rows[name].push({ id, ...fields });
    }
  }
  const input = JSON.stringify({ version: 2, schema: before.schema, next, rows },
    (_, value) => typeof value === "bigint" ? String(value) : value) + "\n";
  return { input, expected };
}

const duplicate = fixture("member", true).input;
const diagnostic = 'stored constraints fail member: [{"field":"email","message":"email must be unique"}]';
for (const { empty, loadState, enums, account } of [before, after]) {
  const tables = empty();
  assert.throws(() => loadState(duplicate, tables, enums, account, false), { message: diagnostic });
  assert.deepEqual(tables, empty());
}

function sample({ empty, loadState, enums, account }, { input, expected }) {
  const tables = empty();
  const start = performance.now();
  const migrated = loadState(input, tables, enums, account, false);
  const elapsed = performance.now() - start;
  assert.equal(migrated, false);
  assert.deepEqual([...tables].map(([name, t]) => [name, t.next, [...t.rows]]), expected);
  return Number(elapsed.toFixed(3));
}

function measure(path) {
  const data = fixture(path);
  const times = { before: [], after: [] };
  for (let i = -warmupPairs; i < measuredPairs; i++) {
    const order = i % 2 ? ["after", "before"] : ["before", "after"];
    for (const side of order) {
      const ms = sample(side === "before" ? before : after, data);
      if (i >= 0) times[side].push(ms);
    }
  }
  const report = samplesMs => ({
    samplesMs, medianMs: [...samplesMs].sort((a, b) => a - b)[Math.floor(measuredPairs / 2)],
  });
  return { input: describe(data.input), before: report(times.before), after: report(times.after) };
}

console.log(JSON.stringify({
  node: process.version, platform: process.platform, arch: process.arch,
  script: describe(readFileSync(new URL(import.meta.url))),
  files: { before: before.files, after: after.files },
  rowsPerCase: count, warmupPairs, measuredPairs, firstMeasured: "before", alternating: true,
  duplicate: { input: describe(duplicate), diagnostic },
  member: measure("member"), task: measure("task"),
}, null, 2));
