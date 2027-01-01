import { div, toJSON, evalComputed, withCollectionRollups, withRollups } from "./runtime.js";
import assert from "node:assert/strict";
import { security } from "./security.mjs";
import { changedEnums, loadState, migrateSnapshot, stateSchema, constraintErrors, liveConstraintErrors } from "./state.mjs";
let now = 0;
const guard = security({ now: () => now });
const anonymous = { headers: {} }, issued = guard.issue(anonymous);
const request = { headers: { cookie: issued.cookie.split(";")[0], "x-csrf-token": issued.token } };
assert.equal(guard.valid(request), true);
assert.equal(guard.valid({ headers: { cookie: request.headers.cookie } }), false);
assert.equal(guard.valid({ headers: { ...request.headers, "x-csrf-token": "0".repeat(64) } }), false);
const signed = { headers: { ...request.headers, cookie: request.headers.cookie + "; sid=" + "a".repeat(64) } };
assert.equal(guard.valid(signed), false, "anonymous token cannot authorize a signed-in session");
signed.headers["x-csrf-token"] = guard.issue(signed).token;
assert.equal(guard.valid(signed), true);
assert.equal(guard.valid({ headers: { ...signed.headers, cookie: request.headers.cookie + "; sid=" + "b".repeat(64) } }), false);
for (let n = 0; n < 5; n++) assert.equal(guard.attempt("one", "alice"), true);
assert.equal(guard.attempt("two", "alice"), false, "login limit survives changing IP");
for (let n = 0; n < 15; n++) assert.equal(guard.attempt("one", "user" + n), true);
assert.equal(guard.attempt("one", "fresh"), false, "IP limit survives changing login");
now = 60000; assert.equal(guard.attempt("one", "alice"), true);
const field = (name) => ({ name, type: "int" });
const booking = { name: "Booking", path: "booking", fields: [field("room"), field("start"), field("end")], constraints: [{ name: "no_overlap", other: "booking", fields: ["start"], test: (r, o) => r.room !== o.room || r.end <= o.start || r.start >= o.end }] };
const tables = new Map([["booking", { ent: booking, rows: new Map([[1n, { id: 1n, room: 1n, start: 0n, end: 10n }]]), next: 2n }]]);
assert.deepEqual(constraintErrors(tables), []);
assert.equal(constraintErrors(tables, { path: "booking", id: 2n, row: { id: 2n, room: 1n, start: 9n, end: 12n } }).length, 1);
assert.deepEqual(constraintErrors(tables, { path: "booking", id: 2n, row: { id: 2n, room: 1n, start: 10n, end: 12n } }), []);
assert.equal(tables.get("booking").rows.size, 1, "candidate checks cannot publish rows");
const child = { name: "Child", path: "child", fields: [field("value")], constraints: [{ name: "limit", other: "booking", fields: ["value"], test: (r, o) => r.value <= o.end }] };
tables.set("child", { ent: child, rows: new Map([[1n, { id: 1n, value: 8n }]]), next: 2n });
assert.equal(constraintErrors(tables, { path: "booking", id: 1n, row: { id: 1n, room: 1n, start: 0n, end: 7n } }).length, 1, "incoming row changes recheck dependent entities");
// The live path assumes the baseline has already passed the exhaustive check.
// Compare the complete result, including which rule wins and its field, for
// changes at different positions in each table's insertion order.
{
  const big = 9007199254740993n;
  const ids = [big, 2n, big + 1n];
  const makeRows = () => new Map(ids.map(id => [id, { id, value: 0n }]));
  const rule = (name, other, test) => ({ name, other, fields: [name], test });
  const a = { name: "A", path: "a", constraints: [
    rule("same", "a", (r, o) => r.value <= o.value),
    rule("outgoing", "b", (r, o) => r.value <= o.value),
  ] };
  const b = { name: "B", path: "b", constraints: [
    rule("incoming", "a", (r, o) => r.value <= o.value),
    rule("trap", "a", (r, o) => { if (r.value === 2n || o.value === 2n) throw Error("trap"); return true; }),
  ] };
  const fixture = new Map([["a", { ent: a, rows: makeRows(), next: big + 2n }],
    ["b", { ent: b, rows: makeRows(), next: big + 2n }]]);
  assert.deepEqual(constraintErrors(fixture), []);
  const before = structuredClone([...fixture].map(([path, t]) => [path, [...t.rows], t.next]));
  for (const path of ["a", "b"]) for (const id of [...ids, big + 2n]) {
    for (const value of [-1n, 0n, 1n, 2n]) {
      const change = { path, id, row: { id, value } };
      assert.deepEqual(liveConstraintErrors(fixture, change), constraintErrors(fixture, change),
        `${path} ${id} value ${value}`);
    }
    const change = { path, id, row: null };
    assert.deepEqual(liveConstraintErrors(fixture, change), constraintErrors(fixture, change),
      `${path} ${id} delete`);
  }
  assert.deepEqual([...fixture].map(([path, t]) => [path, [...t.rows], t.next]), before,
    "candidate checks leave the baseline unchanged");
}
{
  const throwing = { name: "Throwing", path: "throwing", constraints: [{ name: "trap", other: "other", fields: ["value"],
    test: (r, o) => { if (r.value === 2n || o.value === 2n) throw Error("trap"); return true; } }] };
  const fixture = new Map([["throwing", { ent: throwing, rows: new Map([[1n, { id: 1n, value: 0n }]]) }],
    ["other", { ent: { name: "Other", path: "other" }, rows: new Map([[1n, { id: 1n, value: 0n }]]) }]]);
  assert.deepEqual(constraintErrors(fixture), []);
  for (const path of ["throwing", "other"]) {
    const change = { path, id: 1n, row: { id: 1n, value: 2n } };
    assert.deepEqual(liveConstraintErrors(fixture, change), constraintErrors(fixture, change));
    assert.deepEqual(liveConstraintErrors(fixture, change), [{ field: path === "throwing" ? "value" : "",
      message: "Throwing: trap cross-row constraint failed" }]);
  }
}
{
  // Compare the exact subsequence touching a replaced or appended row,
  // including incoming pairs before and after the outgoing scan.
  const calls = [];
  const ent = { name: "Order", constraints: [{ name: "all", other: "order", fields: [],
    test: (r, o) => { calls.push([r.id, o.id]); return true; } }] };
  const rows = new Map([9n, 4n, 8n].map(id => [id, { id }]));
  const fixture = new Map([["order", { ent, rows }]]);
  for (const id of [4n, 10n]) {
    const change = { path: "order", id, row: { id } };
    calls.length = 0;
    assert.deepEqual(constraintErrors(fixture, change), []);
    const expected = calls.filter(pair => pair.includes(id));
    calls.length = 0;
    assert.deepEqual(liveConstraintErrors(fixture, change), []);
    assert.deepEqual(calls, expected);
  }
}
{
  let calls = 0, unrelatedCalls = 0;
  const ent = { name: "Large", path: "large", constraints: [{ name: "pairs", other: "large", fields: [],
    test: () => { calls++; return true; } }] };
  const unrelated = { name: "Unrelated", path: "unrelated", constraints: [{ name: "pairs", other: "unrelated", fields: [],
    test: () => { unrelatedCalls++; return true; } }] };
  const rows = new Map(Array.from({ length: 2048 }, (_, i) => [BigInt(i + 1), { id: BigInt(i + 1) }]));
  const fixture = new Map([["large", { ent, rows }], ["unrelated", { ent: unrelated, rows: new Map([[1n, { id: 1n }], [2n, { id: 2n }]]) }]]);
  for (const [change, expected] of [
    [{ path: "large", id: 100n, row: { id: 100n } }, 4094],
    [{ path: "large", id: 100n, row: null }, 0],
    [{ path: "large", id: 2049n, row: { id: 2049n } }, 4096],
  ]) {
    calls = 0; unrelatedCalls = 0;
    assert.deepEqual(liveConstraintErrors(fixture, change), []);
    assert.equal(calls, expected);
    assert.equal(unrelatedCalls, 0, "live checks do not scan unrelated rules");
  }
}
{
  let calls = 0;
  const ent = { name: "Invalid", path: "invalid", constraints: [{ name: "pairs", other: "invalid", fields: ["value"],
    test: (r, o) => { calls++; return !(r.id === 3n && o.id === 2n); } }] };
  const fixture = new Map([["invalid", { ent, rows: new Map([1n, 2n, 3n].map(id => [id, { id }])) }]]);
  assert.deepEqual(constraintErrors(fixture), [{ field: "value", message: "Invalid: pairs cross-row constraint failed" }]);
  assert.equal(calls, 6, "exhaustive validation still scans an invalid baseline");
}
const oldEntity = { name: "Item", path: "item", fields: [field("begin")] };
const entity = { name: "Item", path: "item", fields: [field("start"), { name: "label", type: "string" }], migrations: [{ field: "start", inputs: [field("begin")], value: (o) => o.begin + 1n }, { field: "label", inputs: [], value: () => "new" }] };
const bytes = JSON.stringify({ version: 2, schema: stateSchema([oldEntity], {}), next: { item: "100" }, rows: { item: [{ id: "3", begin: "41" }] } });
const state = () => new Map([["item", { ent: entity, rows: new Map(), next: 1n }]]);
assert.throws(() => loadState(bytes, state(), {}, null, false), /schema changed/);
const target = state(); assert.equal(loadState(bytes, target, {}, null, true), true);
assert.deepEqual(target.get("item").rows.get(3n), Object.assign(Object.create(null), { id: 3n, start: 42n, label: "new" }));
assert.equal(target.get("item").next, 100n);
const failing = state(); failing.get("item").ent = { ...entity, rules: [{ fields: ["start"], text: "limit", test: (r) => r.start < 1n }] };
assert.throws(() => loadState(bytes, failing, {}, null, true), /constraints fail/);
assert.equal(failing.get("item").rows.size, 0, "failed migration publishes no state");
const missing = state(); missing.get("item").ent = { ...entity, migrations: [] };
assert.throws(() => loadState(bytes, missing, {}, null, true), /explicit migration/);
const trap = state(); trap.get("item").ent = { ...entity, migrations: [{ field: "start", inputs: [field("begin")], value: () => { throw new Error("overflow"); } }, entity.migrations[1]] };
assert.throws(() => loadState(bytes, trap, {}, null, true), /migration failed/);
const badId = JSON.stringify({ version: 1, next: { item: "4" }, rows: { item: [{ id: "3", start: "1", label: "x" }, { id: "3", start: "2", label: "y" }] } });
assert.throws(() => loadState(badId, state(), {}, null, false), /invalid stored row/);
const protoField = { name: "__proto__", type: "string" };
const protoBefore = { name: "Proto", path: "proto", fields: [protoField] };
const protoAfter = { ...protoBefore, fields: [protoField, { name: "marker", type: "string" }], migrations: [{ field: "__proto__", inputs: [protoField], value: (o) => o.__proto__ + "!" }, { field: "marker", inputs: [], value: () => "new" }] };
const protoBytes = JSON.stringify({ version: 2, schema: stateSchema([protoBefore], {}), next: { proto: "2" }, rows: { proto: [JSON.parse('{"id":"1","__proto__":"text"}')] } });
const protoTarget = new Map([["proto", { ent: protoAfter, rows: new Map(), next: 1n }]]);
assert.equal(loadState(protoBytes, protoTarget, {}, null, true), true);
assert.deepEqual(protoTarget.get("proto").rows.get(1n), Object.assign(Object.create(null), JSON.parse('{"__proto__":"text!","marker":"new"}'), { id: 1n }));
// Offline review replays canonical historical storage, then runs the new
// app's transformations once. No account may inherit another login's hash.
{
  const account = { entity: "member", login: "email" };
  const email = { name: "email", type: "string" };
  const previous = { path: "member", fields: [email, field("score"), protoField] };
  const db = { version: 2, schema: stateSchema([previous], {}), next: { member: "19" },
    rows: { member: [JSON.parse('{"id":"7","email":"a@example.test","score":"42","__proto__":"old"}')] } };
  const auth = JSON.stringify({ version: 2, passwords: { 7: "a".repeat(32) + ":" + "b".repeat(64) }, sessions: {} }) + "\n";
  const audit = '{"seq":1,"at":"2026-01-01T00:00:00.000Z","by":null,"entity":"member","id":7,"action":"create","changes":{"password":[null,"changed"]}}\n';
  const backup = () => JSON.stringify({ version: 1, db: JSON.stringify(db) + "\n", auth, audit }) + "\n";
  function encode(tables, enums = {}) {
    const next = Object.create(null), rows = Object.create(null);
    for (const [path, table] of tables) {
      next[path] = String(table.next);
      rows[path] = [...table.rows.values()].map(row => JSON.parse(toJSON(table.ent, row, { strInts: true })));
    }
    const schema = stateSchema([...tables.values()].map(t => t.ent), enums);
    return JSON.stringify({ version: 2, schema, next, rows }) + "\n";
  }
  let calls = 0;
  const current = { path: "member", fields: [email, { name: "score", type: "string" }],
    migrations: [{ field: "score", inputs: [field("score")], value: old => { calls++; return String(old.score); } }] };
  const review = (text, ent = current) => migrateSnapshot(text, [ent], {}, account, encode);
  const plan = review(backup());
  assert.equal(plan.changed, true);
  assert.deepEqual(plan.entities, [{ path: "member", status: "retained", rows: 1,
    added: [], removed: ["__proto__"], retyped: ["score"], transformed: ["score"] }]);
  const saved = JSON.parse(plan.copy);
  assert.equal(saved.auth, auth);
  assert.equal(saved.audit, audit);
  assert.equal(JSON.parse(saved.db).next.member, "19");
  assert.deepEqual(JSON.parse(saved.db).rows.member, [{ id: "7", email: "a@example.test", score: "42" }]);
  const replay = review(plan.copy);
  assert.equal(replay.changed, false);
  assert.equal(replay.copy, plan.copy);
  assert.deepEqual(replay.entities[0].transformed, []);
  assert.equal(calls, 1);
  assert.throws(() => review(backup().trimEnd()), /canonical/);
  // Case order matters even without descriptor changes. A retained migration
  // can run again when another field changes, yet leave some values intact.
  {
    const before = { Stage: ["Open", "Closed"], Removed: ["A"], Same: ["Old"] };
    const after = { Same: ["Old"], Stage: ["Closed", "Open"], Added: ["Z", "A"] };
    assert.deepEqual(changedEnums(before, after), [
      { name: "Added", before: null, after: ["Z", "A"] },
      { name: "Removed", before: ["A"], after: null },
      { name: "Stage", before: ["Open", "Closed"], after: ["Closed", "Open"] },
    ]);
    assert.deepEqual(changedEnums(before, structuredClone(before)), []);

    const prior = { path: "item", fields: ["z", "a", "same", "type"].map(field) };
    const rows = [{ id: "9", z: "1", a: "9007199254740992", same: "4", type: "5" },
      { id: "2", z: "0", a: "0", same: "3", type: "7" }];
    const input = JSON.stringify({ version: 2, schema: stateSchema([prior], {}),
      next: { item: "10" }, rows: { item: rows } }) + "\n";
    const text = JSON.stringify({ version: 1, db: input,
      auth: '{"version":2,"passwords":{},"sessions":{}}\n', audit: "" }) + "\n";
    const updated = { path: "item", fields: [field("z"), field("a"), field("same"),
      { name: "type", type: "string" }, field("extra")], migrations: [
      { field: "z", inputs: [field("z")], value: o => 2n * o.z },
      { field: "a", inputs: [field("a")], value: o => o.a + 1n },
      { field: "same", inputs: [field("same")], value: o => o.same },
      { field: "type", inputs: [field("type")], value: o => String(o.type) },
      { field: "extra", inputs: [], value: () => 1n },
    ] };
    const migrate = source => migrateSnapshot(source, [updated], {}, null, encode);
    const result = migrate(text);
    assert.deepEqual(result.entities, [{ path: "item", status: "retained", rows: 2,
      added: ["extra"], removed: [], retyped: ["type"], transformed: ["a", "extra", "same", "type", "z"],
      changed_counts: [{ field: "a", rows: 2 }, { field: "z", rows: 1 }] }]);
    assert.deepEqual(migrate(result.copy).entities, [{ path: "item", status: "retained", rows: 2,
      added: [], removed: [], retyped: [], transformed: [] }]);
  }
  assert.throws(() => review(backup(), { ...current, migrations: [] }), { code: "MIGRATION_FAILED" });
  assert.throws(() => review(backup(), { ...current, migrations: [{ ...current.migrations[0],
    value: () => { throw new Error("private input"); } }] }), { code: "MIGRATION_FAILED" });
  assert.throws(() => review(backup(), { ...current, rules: [{ text: "blocked", test: () => false }] }),
    { code: "CONSTRAINT_FAILED", message: /constraints/ });
  assert.throws(() => review(backup(), { ...current, migrations: [...current.migrations,
    { field: "email", inputs: [], value: () => "b@example.test" }] }), { code: "ACCOUNT_CHANGED", message: /login changed/ });
  previous.fields[2] = { ...protoField, unexpected: true };
  assert.throws(() => review(backup()), /schema changed/);
}
// A request sees all children, even when only some parents are selected.
{
  const a = 2n ** 53n, b = a + 1n, max = 2n ** 63n - 1n;
  const parents = [b, 1n, a].map((id) => Object.freeze({ id }));
  const detail = {
    fields: [field("owner"), field("backup"), field("value"), field("den"),
      { name: "weight", type: "float" }, { name: "done", type: "bool" }],
    computed: [{ ...field("ratio"), value: (row) => div(8n, row.den) }],
    canRead: { test: () => false },
  };
  const measure = (name, kind, field, type = "int", via = "owner") =>
    ({ name, child: "detail", via, kind, field, type });
  const rollups = [
    measure("all", "count"), measure("complete", "count", "done"),
    measure("total", "sum", "value"), measure("weight", "sum", "weight", "float"),
    measure("ratio", "sum", "ratio"), measure("alternate", "count", null, "int", "backup"),
  ];
  const parent = { rollups, computed: rollups.map(({ name, type }) => ({ name, type, value: (r) => r[name] })) };
  const items = [
    { owner: a, backup: b, value: max, weight: 1e16, done: true, den: 2n },
    { owner: b, backup: a, value: 3n, weight: 0.5, done: false, den: 1n },
    { owner: a, backup: b, value: 1n, weight: 1, done: false, den: 0n },
    { owner: a, backup: b, value: -1n, weight: -1e16, done: true, den: 4n },
  ];
  let visits = 0;
  const kids = (path) => {
    assert.equal(path, "detail");
    return { ent: detail, rows: (function* () {
      for (const item of items) { visits++; yield item; }
    })() };
  };
  const values = (rows) => rows.map((r) => [r.id, ...Object.values(evalComputed(parent, r))]);
  const check = (selected, expected, oldVisits) => {
    visits = 0;
    const original = values(selected.map((r) => withRollups(parent, r, kids)));
    assert.deepEqual(original, expected);
    assert.equal(visits, oldVisits);
    visits = 0;
    assert.deepEqual(values(withCollectionRollups(parent, selected, kids)), original);
    assert.equal(visits, 2 * items.length); // one pass per reference, independent of parent count
  };
  // Both failing aggregates stop at child three on the single-row path.
  check(parents, [
    [b, 1n, 0n, 3n, 0.5, 8n, 3n],
    [1n, 0n, 0n, 0n, 0, 0n, 0n],
    [a, 3n, 2n, { error: "overflow" }, 0, { error: "division_by_zero" }, 1n],
  ], 3 * 6 * 4 - 2);

  // MAX - 1 + 1 succeeds and (1e16 - 1e16) + 1 retains the unit.
  items[2].den = 1n;
  [items[2], items[3]] = [items[3], items[2]];
  check([parents[2]], [[a, 3n, 2n, max, 1, 14n, 1n]], 6 * 4);
  items.length = 0;
  check([parents[0]], [[b, 0n, 0n, 0n, 0, 0n, 0n]], 0);
  const unused = () => assert.fail("unexpected child read");
  assert.deepEqual(withCollectionRollups(parent, [], unused), []);
  assert.equal(withCollectionRollups({}, parents, unused), parents);
}
console.log("v3 runtime contracts passed");
