// The original module keeps main and the depth global private.
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";

const unexpected = () => assert.fail("unexpected arithmetic import");
const guard = new Error("depth limit");
const env = {
  spx_add: unexpected, spx_sub: unexpected, spx_mul: unexpected,
  spx_div: unexpected, spx_rem: unexpected, spx_neg: unexpected,
  spx_contract_fail(code) {
    assert.equal(code, 18);
    throw guard;
  },
};
const results = {};
for (const name of ["entry", "mutant"]) {
  const {instance} = await WebAssembly.instantiate(readFileSync(name + ".wasm"), {env});
  const {main, depth} = instance.exports;
  assert.equal(depth.value, 0);
  const answer = main();
  assert.equal(typeof answer, "bigint");
  assert.equal(depth.value, 0);
  depth.value = 254;
  assert.equal(main(), answer);
  assert.equal(depth.value, 254);
  for (const before of [255, 256]) {
    depth.value = before;
    assert.throws(() => main(), error => error === guard);
    assert.equal(depth.value, 257);
  }
  results[name] = answer.toString();
}
process.stdout.write(JSON.stringify(results) + "\n");
