import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

assert.equal(process.argv.length, 4, "usage: node check-action-witness.mjs REPORT MISWIRED_SITE");
const report = JSON.parse(readFileSync(process.argv[2]));
const schema = await import(pathToFileURL(resolve(process.argv[3], "schema.js")));
assert.equal(report.schema, "semaprax.web-action-proof.v1");
assert.equal(report.status, "refuted");
assert.equal(report.input.source, schema.sourceDigest);
const rows = report.functions.filter(row => row.id === "requests.finish");
assert.equal(rows.length, 1);
assert.equal(rows[0].status, "refuted");
const failures = rows[0].obligations.filter(row => row.status === "refuted" && row.phase === "ensures" && row.index === 0);
assert.equal(failures.length, 1);
const failure = failures[0];
assert.equal(failure.replay.status.domain_id, "semaprax.contract.v1");
assert.equal(failure.replay.status.code, 2);
assert.equal(failure.replay.failure.function, "requests.finish");
assert.equal(failure.replay.clause, failure.clause);
const entity = schema.entities.find(item => item.path === "request");
assert.ok(entity);
const finish = entity.actions.find(action => action.name === "finish");
assert.ok(finish);
const samples = failure.example ? [failure, failure.example] : [failure];
for (const { args, replay } of samples) {
  for (const key of ["status", "clause", "failure"]) assert.deepEqual(replay[key], failure.replay[key]);
  assert.ok(Array.isArray(args) && args.length === 2);
  for (const value of args) assert.ok(typeof value === "string" && /^(0|-[1-9][0-9]*|[1-9][0-9]*)$/.test(value));
  const [state, ticket] = args.map(BigInt);
  assert.ok(state >= 4n && state <= 9223372036854775807n && [1n, 2n].includes(state & 3n));
  assert.ok(ticket > 0n && ticket <= 2305843009213693951n);
  assert.equal(ticket, state >> 2n);
  assert.throws(() => finish.apply({ id: 1n, title: "A", state }, { input_ticket: ticket }),
    error => error?.code === "postcondition");
}
console.log(JSON.stringify({ replayed: samples.length }));
