// Private Core Wasm fixture. Each push consumes and replaces one handle.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const [file, mode, capacities] = process.argv.slice(2);
const expected = JSON.parse(capacities);
const owners = new Map();
let next = 0n;
let count = 0;
const rejected = new Error("precondition");
function get(owner, tag) {
  assert.equal(tag, 1);
  assert.ok(owners.has(owner), "stale or absent handle");
  return owners.get(owner);
}
function checked(value) {
  assert.equal(BigInt.asIntN(64, value), value);
  return value;
}
const env = {
  spx_add: (a, b) => checked(a + b),
  spx_sub: (a, b) => checked(a - b),
  spx_mul: (a, b) => checked(a * b),
  spx_div: (a, b) => checked(a / b),
  spx_rem: (a, b) => { checked(a / b); return a % b; },
  spx_neg: a => checked(-a),
  spx_contract_fail(code) {
    assert.equal(code, 9); // Core Wasm STATUS_REQUIRES_FALSE
    throw rejected;
  },
  spx_vec_with_capacity(tag, capacity) {
    assert.equal(tag, 1);
    assert.equal(Number(capacity), expected[count++]);
    assert.ok(capacity >= 0n && capacity <= 8192n);
    owners.set(++next, { capacity, values: [] });
    return next;
  },
  spx_vec_push(owner, tag, value) {
    const vec = get(owner, tag);
    assert.ok(vec.values.length < vec.capacity);
    vec.values.push(checked(value));
    owners.delete(owner);
    owners.set(++next, vec);
    return next;
  },
  spx_vec_len: (owner, tag) => BigInt(get(owner, tag).values.length),
  spx_vec_capacity: (owner, tag) => get(owner, tag).capacity,
  spx_vec_get(owner, tag, index) {
    const values = get(owner, tag).values;
    assert.ok(index >= 0n && index < values.length);
    return values[index];
  },
  spx_vec_drop(owner) {
    assert.ok(owners.delete(owner), "duplicate or invalid drop");
  },
};
const { instance } = await WebAssembly.instantiate(readFileSync(file), { env });
if (mode === "reject") {
  assert.throws(() => instance.exports.semaprax_main(), error => error === rejected);
  assert.equal(count, expected.length);
  // A thrown host import aborts the instance. Its handles are host-owned.
  owners.clear();
} else {
  for (let attempt = 0; attempt < 2; ++attempt) {
    count = 0;
    assert.equal(instance.exports.semaprax_main(), 0n);
    assert.equal(count, expected.length);
    assert.equal(owners.size, 0, "leaked vector");
  }
}
