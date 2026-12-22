// Run the emitted module and its authenticated scalar runtime twice.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { webcrypto } from "node:crypto";
import { instantiateBytes, semanticStatus } from "./semaprax.mjs";

globalThis.crypto ??= webcrypto;
function decimal(value) {
  if (typeof value !== "bigint") throw new TypeError("expected i64");
  return value.toString();
}

let events;
async function linkTraced(bytes) {
  const instantiate = WebAssembly.instantiate;
  let links = 0;
  try {
    WebAssembly.instantiate = function (source, imports, ...options) {
      links++;
      const env = { ...imports.env };
      for (const name of ["spx_add", "spx_sub", "spx_mul", "spx_div", "spx_rem", "spx_neg"]) {
        const operation = env[name];
        assert.equal(typeof operation, "function");
        env[name] = function (...args) {
          // A throwing import leaves a final event with operands but no result.
          const event = [name, ...args.map(decimal)];
          events.push(event);
          const value = Reflect.apply(operation, this, args);
          event.push(decimal(value));
          return value;
        };
      }
      return Reflect.apply(instantiate, this, [source, { ...imports, env }, ...options]);
    };
    const result = await instantiateBytes(bytes);
    assert.equal(links, 1);
    return result;
  } finally {
    WebAssembly.instantiate = instantiate;
  }
}

function call(instance, inputs) {
  const select = instance.exports.spx_scalar_6170702e73656c656374;
  if (typeof select !== "function" || select.length !== 2) throw Error("missing binary app.select");
  try {
    return { value: decimal(select(...inputs.map(BigInt))) };
  } catch (error) {
    const status = semanticStatus(error);
    if (status === null) throw error;
    return { status };
  }
}

const bytes = readFileSync(process.argv[2]);
const { instance: plain } = await instantiateBytes(bytes);
const { instance: traced } = await linkTraced(bytes);
assert.notEqual(plain, traced);
for (const inputs of JSON.parse(readFileSync(0, "utf8"))) {
  const result = call(plain, inputs);
  events = [];
  assert.deepEqual(call(traced, inputs), result);
  process.stdout.write(JSON.stringify({ inputs, events, ...result }) + "\n");
}
