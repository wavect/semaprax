// node check-stock.mjs NORMAL WRONG_EMPTY UNGUARDED_OVERFLOW
import assert from "node:assert/strict";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

assert.equal(process.argv.length, 5, "pass normal, wrong-empty and unguarded generated site directories");
async function reserve(directory) {
  const schema = await import(pathToFileURL(resolve(directory, "schema.js")).href);
  const matches = schema.entities.filter(entity => entity.path === "stock");
  assert.equal(matches.length, 1);
  const actions = matches[0].actions.filter(action => action.name === "reserve");
  assert.equal(actions.length, 1);
  return actions[0].apply;
}
const [normal, wrong, unguarded] = await Promise.all(process.argv.slice(2).map(reserve));
const row = { title: "Widget", available: 10n, reserved: 3n, empty: false };
const check = (actual, expected) => {
  assert.equal(actual.title, row.title);
  for (const [key, value] of Object.entries(expected)) assert.equal(actual[key], value, key);
};
check(normal(row, { input_units: 4n }), { available: 6n, reserved: 7n, empty: false });
check(normal(row, { input_units: 10n }), { available: 0n, reserved: 13n, empty: true });
for (const units of [0n, -1n, 11n]) {
  assert.throws(() => normal(row, { input_units: units }), error => error?.code === "precondition");
}
const overflow = { ...row, reserved: 9223372036854775807n };
assert.throws(() => normal(overflow, { input_units: 1n }), error => error?.code === "precondition");
assert.throws(() => wrong(row, { input_units: 10n }), error => error?.code === "postcondition");
assert.throws(() => unguarded(overflow, { input_units: 1n }), error => error?.code === "overflow");
console.log("stock action checks passed");
