// Private Core Wasm fixture. Only literal byte arrays and one live Vec<i64>
// per case. Check every owner transition and reject unexpected allocation.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const [file, ...capacities] = process.argv.slice(2);
let token = 0n;
let data;
let length;
let next;

function check(owner, tag) {
  assert.equal(tag, 1);
  assert.ok(data && token === owner, "stale or absent Vec owner");
}

function checked(value) {
  assert.equal(BigInt.asIntN(64, value), value, "i64 overflow");
  return value;
}

function bytesOf(carrier) {
  const bits = BigInt.asUintN(64, carrier);
  const start = Number(bits >> 32n);
  const size = Number(bits & 0xffffffffn);
  assert.ok(start < 0x40000000, "expected an untagged literal");
  const memory = instance.exports.__spx_byte_memory ?? instance.exports.memory;
  return new Uint8Array(memory.buffer, start, size);
}

const env = {
  spx_add: (a, b) => checked(a + b),
  spx_sub: (a, b) => checked(a - b),
  spx_mul: (a, b) => checked(a * b),
  spx_div: (a, b) => checked(a / b),
  spx_rem: (a, b) => { checked(a / b); return a % b; },
  spx_neg: a => checked(-a),
  spx_contract_fail: code => assert.fail(`contract failure ${code}`),
  spx_bytes_get(carrier, index) {
    const bytes = bytesOf(carrier);
    const offset = BigInt.asUintN(64, index);
    return offset < bytes.length ? bytes[Number(offset)] : -1;
  },
  spx_bytes_copy: () => assert.fail("unexpected byte copy"),
  spx_bytes_drop: () => assert.fail("unexpected byte drop"),
  spx_bytes_as_slice(carrier) {
    bytesOf(carrier);
    return carrier;
  },
  spx_vec_with_capacity(tag, capacity) {
    assert.equal(tag, 1);
    assert.equal(data, undefined);
    assert.equal(capacity, BigInt(capacities[next++]));
    assert.ok(capacity >= 0n && capacity <= 8192n);
    data = new BigInt64Array(Number(capacity));
    length = 0n;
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
  spx_vec_drop(owner) {
    check(owner, 1);
    assert.equal(length, BigInt(data.length));
    data = undefined;
  },
  spx_vec_reserve_exact: () => assert.fail("unexpected growth"),
  spx_vec_clear: () => assert.fail("unexpected clear"),
};

const { instance } = await WebAssembly.instantiate(readFileSync(file), { env });
for (let run = 0; run < 2; run++) {
  next = 0;
  assert.equal(instance.exports.semaprax_main(), 0n);
  assert.equal(data, undefined, "live Vec after return");
  assert.equal(next, capacities.length);
}
