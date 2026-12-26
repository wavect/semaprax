// Feed only an independently prevalidated, bounded two-literal module on
// stdin. Node executes the actual bytes. This host observes the import ABI
// and compares byte copies without using the production string runtime.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const module = new WebAssembly.Module(readFileSync(0));
const names = [
  "add", "sub", "mul", "div", "rem", "neg", "contract_fail",
  "string_new", "string_eq", "string_clone",
].map(name => "spx_" + name);
assert.deepEqual(WebAssembly.Module.imports(module),
  names.map(name => ({ module: "env", name, kind: "function" })));

let trace;
const env = Object.create(null);
for (const name of names) {
  env[name] = () => assert.fail("unexpected call to " + name);
}
env.spx_string_new = (ptr, len) => {
  assert.ok(trace && trace.events.length < 2, "expected two initial string allocations");
  ptr >>>= 0;
  len >>>= 0;
  const buffer = memory.buffer;
  assert.ok(ptr + len <= buffer.byteLength, "literal outside exported memory");
  const copy = Buffer.from(new Uint8Array(buffer, ptr, len));
  const handle = trace.strings.push(copy);
  trace.events.push(["new", ptr, len, copy.toString("hex"), handle]);
  return BigInt(handle);
};
env.spx_string_eq = (left, right) => {
  assert.equal(trace?.events.length, 2);
  assert.equal(left, 1n);
  assert.equal(right, 2n);
  const equal = Number(trace.strings[0].equals(trace.strings[1]));
  trace.events.push(["eq", 1, 2, equal]);
  return equal;
};

const { memory, semaprax_main: main } = new WebAssembly.Instance(module, { env }).exports;
assert.ok(memory instanceof WebAssembly.Memory);
assert.equal(main.length, 0);

function invoke() {
  trace = { strings: [], events: [] };
  const value = main();
  assert.equal(typeof value, "bigint");
  assert.equal(trace.events.length, 3);
  return { value: value.toString(), events: trace.events };
}

const runs = [invoke(), invoke()];
assert.deepEqual(runs[0], runs[1]);
process.stdout.write(JSON.stringify(runs));
