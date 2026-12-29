// node stored-keys.mjs /path/to/generated/workboard (Node.js 22+)
import assert from "node:assert/strict";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

const generated = file => import(pathToFileURL(resolve(process.argv[2], file)));
const rt = await generated("runtime.js");
const { loadState, constraintErrors } = await generated("state.mjs");
const { entities, enums, account } = await generated("schema.js");
const member = entities.find(e => e.path === "member");
const task = entities.find(e => e.path === "task");
const work = (id, points, title = "Task " + id) =>
  ({ id: String(id), points: String(points), title, stage: "Open", review: "Open" });
const key = (name, value) => ({ name, fields: [name], value });
const title = key("title", row => row.title);
const points = key("points", row => row.points);
const guarded = key("points", row => {
  if (row.points === 13n) throw new rt.Trap("overflow");
  return row.points;
});
const decode = (ent, rows) => rows.map(input => {
  const { row, errors } = rt.decodeRow(ent, enums, input, true);
  assert.deepEqual(errors, []);
  return row;
});

function load(ent, rows, failure) {
  const tables = new Map(entities.map(original => {
    const schema = original.path === ent.path ? ent : original;
    return [schema.path, { ent: schema, rows: new Map([[99n, { id: 99n }]]), next: 100n }];
  }));
  const db = JSON.stringify({ version: 2, rows: { [ent.path]: rows }, next: {} });
  const publish = () => loadState(db, tables, enums, account, false);
  if (failure) {
    const before = new Map([...tables].map(([path, t]) => [path, t.rows]));
    assert.throws(publish, { message: failure });
    for (const [path, t] of tables) {
      assert.equal(t.rows, before.get(path));
      assert.deepEqual([...t.rows], [[99n, { id: 99n }]]);
      assert.equal(t.next, 100n);
    }
  } else {
    publish();
    assert.equal(tables.get(ent.path).rows.size, rows.length);
  }
}

// Reproduce the original per-row scan independently of the snapshot index.
// The only synthetic reference below points into an empty member table.
function reject(ent, inputs, firstId, messages) {
  const rows = decode(ent, inputs);
  for (const row of rows) {
    const errors = [...rt.evalRules(ent, row), ...rt.keyErrors(rt.keysOf(ent, account), row, rows)];
    for (const field of ent.fields) if (field.type === "ref")
      errors.push({ field: field.name, message: "missing reference" });
    if (!errors.length) continue;
    assert.equal(row.id, firstId);
    assert.deepEqual(errors.map(e => e.message), messages);
    return load(ent, inputs, `stored constraints fail ${ent.path}: ${JSON.stringify(errors)}`);
  }
  assert.fail("scan found no constraint failure");
}

const keyed = { ...task, keys: [guarded] };
const a = work(9, 7), duplicate = work(2, 7), trap = work(1, 13);
const unique = "points must be unique";
reject(keyed, [a, duplicate, trap], 9n, [unique]);
reject(keyed, [a, trap, duplicate], 9n, ["stored key points failed: overflow"]);
reject(keyed, [trap, a], 1n, ["key points failed: overflow"]);
reject(keyed, [work(5, 1), a, duplicate], 9n, [unique]);
reject({ ...task, keys: [key("points", row => row.id === 9n ? -0 : +0)] }, [a, duplicate], 9n, [unique]);
load({ ...task, keys: [key("points", () => NaN)] }, [a, duplicate]);
load(keyed, [work(1, "9223372036854775806"), work(2, "9223372036854775807")]);

const email = "worker@example.test";
reject(member, ["3", "1"].map(id => ({ id, email, active: true, viewer: false })), 3n,
  ["email must be unique"]);
const linked = { ...task, keys: [title, points],
  fields: [...task.fields, { name: "owner", type: "ref", ref: "member" }] };
const invalid = [a, duplicate].map(row => ({ ...row, owner: "4", title: "" }));
const rules = rt.evalRules(linked, decode(linked, invalid)[0]);
assert.equal(rules.length, 1);
reject(linked, invalid, 9n, [rules[0].message, "title must be unique", unique, "missing reference"]);

// Mutations must restart iteration for every key and ignore the old self.
const rows = decode(task, [a, work(2, 8), trap]);
for (const others of [rows, new Map(rows.map(row => [row.id, row]))]) {
  const keys = [title, guarded];
  const candidate = { ...rows[2], title: rows[1].title, points: 7n };
  const expected = [{ field: "title", message: "title must be unique" }, { field: "points", message: unique }];
  assert.deepEqual(rt.keyErrors(keys, candidate, others), expected);
  assert.deepEqual(rt.keyErrors(keys, candidate, others, new Set(["points"])), expected.slice(0, 1));
  assert.deepEqual(rt.keyErrors(keys, { ...rows[2], points: 12n }, others), []);
}

// A proposed change can appear on either side of a pairwise rule.
const left = { ...task, constraints: [
  { other: "member", name: "capacity", fields: ["points"], test: (a, b) => a.points <= b.capacity },
] };
const tables = new Map([
  ["task", { ent: left, rows: new Map([[1n, { id: 1n, points: 2n }]]) }],
  ["member", { ent: member, rows: new Map([[1n, { id: 1n, capacity: 3n }]]) }],
]);
assert.deepEqual(constraintErrors(tables), []);
for (const [path, row] of [["task", { id: 1n, points: 4n }], ["member", { id: 1n, capacity: 1n }]]) {
  const change = { path, id: 1n, row };
  assert.equal(constraintErrors(tables, change).length, 1);
  assert.deepEqual(constraintErrors(tables, { ...change, row: null }), []);
  assert.deepEqual(constraintErrors(tables), []);
  assert.equal(tables.get(path).rows.size, 1);
}

const inputs = Array.from({ length: 64 }, (_, i) => work(i + 1, i));
const calls = new Map();
const counted = [title, points].map(k => ({ ...k, value(row) {
  const id = k.name + "/" + row.id;
  calls.set(id, (calls.get(id) ?? 0) + 1);
  return k.value(row);
} }));
load({ ...task, keys: counted }, inputs);
for (const k of counted) for (const row of inputs)
  assert.equal(calls.get(k.name + "/" + row.id), 1, k.name + "/" + row.id);
console.log("Workboard stored key diagnostics, publication and evaluation counts passed");
