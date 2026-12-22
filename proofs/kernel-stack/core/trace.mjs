// The first instance runs the authenticated bytes with the original bindings.
import assert from "node:assert/strict";
import { webcrypto } from "node:crypto";
import { readFileSync } from "node:fs";
import { instantiateBytes, semanticStatus } from "./semaprax.mjs";

globalThis.crypto ??= webcrypto;
const raw = readFileSync("app.wasm");
const { instance: plain } = await instantiateBytes(raw);
assert.deepEqual(Object.keys(plain.exports), ["semaprax_main"]);

function invoke(instance) {
  try {
    const value = instance.exports.semaprax_main();
    assert.equal(typeof value, "bigint");
    return { value: value.toString() };
  } catch (error) {
    const status = semanticStatus(error);
    if (status === null) throw error;
    return { status };
  }
}

const outcome = invoke(plain);
assert.deepEqual(invoke(plain), outcome);

const names = ["add", "sub", "mul", "div", "rem", "neg", "contract_fail"];
let events;
async function linkTraced() {
  // The runtime authenticates the pristine module again. Substitute the
  // extra-export copy only at this second link, never on disk in the package.
  const exposed = readFileSync("exposed.wasm");
  const original = WebAssembly.instantiate;
  let links = 0;
  try {
    WebAssembly.instantiate = function (source, imports, ...options) {
      assert.equal(++links, 1);
      assert.deepEqual(Buffer.from(source), raw);
      const env = { ...imports.env };
      names.forEach((name, slot) => {
        const key = "spx_" + name;
        const operation = env[key];
        assert.equal(typeof operation, "function");
        env[key] = function (...args) {
          assert.ok(events.length < 65536, "import trace limit");
          for (const arg of args) assert.equal(typeof arg, slot === 6 ? "number" : "bigint");
          const event = [slot, args.map(String), null];
          events.push(event);
          const result = Reflect.apply(operation, this, args);
          assert.equal(typeof result, "bigint");
          event[2] = result.toString();
          return result;
        };
      });
      return Reflect.apply(original, this, [exposed, { ...imports, env }, ...options]);
    };
    const { instance } = await instantiateBytes(raw);
    assert.equal(links, 1);
    return instance;
  } finally {
    WebAssembly.instantiate = original;
  }
}

const traced = await linkTraced();
assert.notEqual(plain, traced);
assert.deepEqual(Object.keys(traced.exports), ["semaprax_main", "depth"]);
const { depth } = traced.exports;
assert.equal(depth.value, 0);

function probe() {
  events = [];
  assert.deepEqual(invoke(traced), outcome);
  return { outcome, depth: depth.value >>> 0, events };
}

const first = probe();
assert.deepEqual(probe(), first);
for (const start of [1, 255, 256, 257, 0x7fffffff, 0x80000000, 0xffffffff]) {
  depth.value = start;
  assert.equal(depth.value >>> 0, start);
  assert.deepEqual(probe(), first);
}
process.stdout.write(JSON.stringify(first));
