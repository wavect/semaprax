// These copies expose the otherwise private main function and depth global.
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";

const unexpected = () => assert.fail("unexpected arithmetic import");
const guard = new Error("depth limit");
const starts = [0, 1, 254, 255, 256, 257, 0x7fffffff, 0x80000000, 0xfffffffd, 0xfffffffe, 0xffffffff];
const results = {};
for (const name of ["entry", "mutant", "status"]) {
  const events = [];
  let propagate = true;
  const env = {
    spx_add: unexpected, spx_sub: unexpected, spx_mul: unexpected,
    spx_div: unexpected, spx_rem: unexpected, spx_neg: unexpected,
    spx_contract_fail(code) {
      events.push([code, depth.value >>> 0]);
      if (propagate) throw guard;
    },
  };
  const {instance} = await WebAssembly.instantiate(readFileSync(name + ".wasm"), {env});
  const {main, depth} = instance.exports;
  assert.equal(depth.value, 0);
  const rows = [];
  for (const before of starts) {
    for (const mode of ["throw", "return"]) {
      events.length = 0;
      propagate = mode === "throw";
      depth.value = before;
      let answer = null;
      let outcome;
      try {
        const value = main();
        assert.equal(typeof value, "bigint");
        answer = value.toString();
        outcome = "returned";
      } catch (error) {
        if (error === guard) outcome = "host_exception";
        else if (error instanceof WebAssembly.RuntimeError) outcome = "wasm_trap";
        else throw error;
      }
      rows.push({before, mode, outcome, answer, events: events.slice(), after: depth.value >>> 0});
    }
  }
  results[name] = rows;
}
process.stdout.write(JSON.stringify(results) + "\n");
