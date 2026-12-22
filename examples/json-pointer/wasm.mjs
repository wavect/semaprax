// Private fixture for the literal byte arrays emitted by verify.py.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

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
};

const { instance } = await WebAssembly.instantiate(readFileSync(process.argv[2]), { env });
for (let run = 0; run < 2; run++) {
  assert.equal(instance.exports.semaprax_main(), 0n);
}
