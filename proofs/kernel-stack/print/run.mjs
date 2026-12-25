// Run a package as a user does, then record its import calls.
import assert from "node:assert/strict";
import { webcrypto } from "node:crypto";
import { readFileSync } from "node:fs";
import { instantiateBytes, semanticStatus } from "./semaprax.mjs";

globalThis.crypto ??= webcrypto;
const raw = readFileSync("app.wasm");
const names = "add sub mul div rem neg contract_fail print_literal_v1 print_i64_v1".split(" ");

function invoke({ instance, output }) {
  let outcome;
  try {
    const value = instance.exports.semaprax_main();
    assert.equal(typeof value, "bigint");
    outcome = { value: value.toString() };
  } catch (error) {
    const status = semanticStatus(error);
    if (status === null) throw error;
    outcome = { status };
  }
  // A package without prints has no `output`.
  const { stdout, stderr } = output?.() ?? { stdout: [], stderr: [] };
  return { outcome, stdout: [...stdout], stderr: [...stderr] };
}

const plain = await instantiateBytes(raw);
assert.deepEqual(Object.keys(plain.instance.exports), ["semaprax_main"]);
const seen = invoke(plain);
assert.deepEqual(invoke(plain), seen);

let events;
const original = WebAssembly.instantiate;
WebAssembly.instantiate = function (source, imports, ...options) {
  assert.deepEqual(Buffer.from(source), raw);
  const env = { ...imports.env };
  names.forEach((name, slot) => {
    const operation = env["spx_" + name];
    if (operation === undefined && slot > 6 && !plain.output) return;
    assert.equal(typeof operation, "function");
    env["spx_" + name] = function (...args) {
      assert.ok(events.length < 65536, "import trace limit");
      const event = [slot, args.map(String), null];
      events.push(event);
      const result = Reflect.apply(operation, this, args);
      if (slot < 7) event[2] = result.toString();
      else assert.equal(result, undefined);
      return result;
    };
  });
  return Reflect.apply(original, this, [readFileSync("exposed.wasm"), { ...imports, env }, ...options]);
};
const traced = await instantiateBytes(raw);
WebAssembly.instantiate = original;
const { depth } = traced.instance.exports;

let first;
for (const start of [0, 1, 255, 256, 257, 0xffffffff]) {
  depth.value = start;
  events = [];
  assert.deepEqual(invoke(traced), seen);
  const row = { ...seen, depth: depth.value >>> 0, events };
  first ??= row;
  assert.deepEqual(row, first);
}
process.stdout.write(JSON.stringify(first));
