// Private Core Wasm fixture. One Vec<i64> per trace, with a new owner token
// on every mutation and one fixed backing array throughout the invocation.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const [file, slots, writes] = process.argv.slice(2);
let token = 0n;
let data;
let length;
let updates;

function check(owner, tag) {
  assert.equal(tag, 1);
  assert.ok(data && token === owner, "stale or absent Vec owner");
}

function checked(value) {
  assert.equal(BigInt.asIntN(64, value), value, "i64 overflow");
  return value;
}

const env = {
  spx_add: (a, b) => checked(a + b),
  spx_sub: (a, b) => checked(a - b),
  spx_mul: (a, b) => checked(a * b),
  spx_div: (a, b) => checked(a / b),
  spx_rem: (a, b) => { checked(a / b); return a % b; },
  spx_neg: a => checked(-a),
  spx_contract_fail: code => assert.fail(`contract failure ${code}`),
  spx_vec_with_capacity(tag, capacity) {
    assert.equal(tag, 1);
    assert.equal(data, undefined);
    assert.equal(capacity, BigInt(slots) + 2n);
    assert.ok(capacity >= 2n && capacity <= 8192n);
    data = new BigInt64Array(Number(capacity));
    length = 0n;
    updates = 0;
    return ++token;
  },
  spx_vec_push(owner, tag, value) {
    check(owner, tag);
    assert.ok(length < data.length);
    data[length++] = value;
    return ++token;
  },
  spx_vec_capacity(owner, tag) {
    check(owner, tag);
    return BigInt(data.length);
  },
  spx_vec_len(owner, tag) {
    check(owner, tag);
    return length;
  },
  spx_vec_get(owner, tag, index) {
    check(owner, tag);
    assert.ok(index >= 0n && index < length);
    return data[index];
  },
  spx_vec_set(owner, tag, index, value) {
    check(owner, tag);
    assert.ok(index >= 0n && index < length);
    data[index] = value;
    updates++;
    return ++token;
  },
  spx_vec_drop(owner) {
    check(owner, 1);
    assert.equal(length, BigInt(data.length));
    assert.equal(updates, Number(writes));
    data = undefined;
  },
  spx_vec_reserve_exact: () => assert.fail("unexpected growth"),
  spx_vec_clear: () => assert.fail("unexpected clear"),
};

const { instance } = await WebAssembly.instantiate(readFileSync(file), { env });
for (let run = 0; run < 2; run++) {
  const before = token;
  assert.equal(instance.exports.semaprax_main(), 0n);
  assert.equal(data, undefined, "live Vec after return");
  assert.equal(token - before, 3n + BigInt(slots) + BigInt(writes));
}
