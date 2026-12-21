// Instrumented test copies expose the otherwise private i32 global.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const fail = () => assert.fail("unexpected arithmetic import");
const guard = new Error("depth limit");
const env = {
  spx_add: fail, spx_sub: fail, spx_mul: fail,
  spx_div: fail, spx_rem: fail, spx_neg: fail,
  spx_contract_fail(code) {
    assert.equal(code, 18);
    throw guard;
  },
};

const incoming = [0, 1, 255, 256, 257, -1, -2147483648, 2147483647];
const results = {};
for (const [name, expected] of Object.entries({original: 0, reset: 1, decrement: 2, guard_operator: 1})) {
  const {instance} = await WebAssembly.instantiate(readFileSync(name + ".wasm"), {env});
  const {depth, spx_scalar_6170702e73656c656374: invoke} = instance.exports;
  for (const before of incoming) {
    depth.value = before;
    if (name === "guard_operator") {
      assert.throws(() => invoke(0n, 0n), error => error === guard);
    } else {
      assert.equal(typeof invoke(0n, 0n), "bigint");
    }
    assert.equal(depth.value, expected);
  }
  results[name] = depth.value;
}
process.stdout.write(JSON.stringify({incoming, results}) + "\n");
