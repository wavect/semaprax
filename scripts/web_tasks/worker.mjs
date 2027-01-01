// Dedicated module worker for the memory-free Project scalar ABI.
// The compiler binds each raw symbol and its all-i64 signature to the plan.
import { PLAN } from "./manifest.mjs";
import { WASM } from "./bytes.mjs";

const { revision, tasks } = PLAN;
const now = () => performance.timeOrigin + performance.now();
const min = -(1n << 63n);
const max = (1n << 63n) - 1n;

class Failure extends Error {}
function requireThat(condition, code) {
  if (!condition) throw new Failure(code);
}

function checked(value, code) {
  requireThat(value >= min && value <= max, `semaprax.arithmetic.v1:${code}`);
  return value;
}

function divide(a, b, remainder) {
  requireThat(b !== 0n, remainder ? "semaprax.arithmetic.v1:6" : "semaprax.arithmetic.v1:4");
  requireThat(a !== min || b !== -1n, remainder ? "semaprax.arithmetic.v1:7" : "semaprax.arithmetic.v1:5");
  return remainder ? a % b : a / b;
}

// Keep selectors aligned with src/wasm/browser_runtime.js.
const env = Object.freeze({
  spx_add: (a, b) => checked(a + b, 1),
  spx_sub: (a, b) => checked(a - b, 2),
  spx_mul: (a, b) => checked(a * b, 3),
  spx_div: (a, b) => divide(a, b, false),
  spx_rem: (a, b) => divide(a, b, true),
  spx_neg: a => checked(-a, 8),
  spx_contract_fail(selector) {
    if (selector === 18) throw new Failure("semaprax.runtime.v1:1");
    if (selector === 9 || selector === 10) throw new Failure(`semaprax.contract.v1:${selector - 8}`);
    throw new Failure("unexpected-selector");
  },
});

// Module.exports cannot reveal private memories. Walk the validated section
// headers before instantiation so even unexported or shared memories fail.
function checkSections(bytes) {
  let cursor = 8;
  while (cursor < bytes.length) {
    const id = bytes[cursor++];
    requireThat(id !== 5, "memory");
    requireThat(id !== 8, "start");
    let size = 0;
    for (let shift = 0; ; shift += 7) {
      const byte = bytes[cursor++];
      size += (byte & 127) * 2 ** shift;
      if (!(byte & 128)) break;
    }
    cursor += size;
  }
}

async function prepare() {
  requireThat(PLAN.memoryBytes === WASM.byteLength, "memory");
  const bytes = new Uint8Array(WASM);
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
  const hex = Array.from(digest, b => b.toString(16).padStart(2, "0")).join("");
  requireThat(hex === PLAN.wasmSha256, "digest");
  const module = await WebAssembly.compile(bytes);
  checkSections(bytes);
  for (const item of WebAssembly.Module.imports(module)) {
    requireThat(item.module === "env" && item.kind === "function" && Object.hasOwn(env, item.name), "import");
  }
  const names = new Set(WebAssembly.Module.exports(module).filter(e => e.kind === "function").map(e => e.name));
  for (const task of tasks) {
    requireThat(/^spx_scalar_(?:[0-9a-f]{2})+$/.test(task.name) && names.has(task.name), "entry");
  }
  return module;
}

function argument(value, source) {
  requireThat(typeof value === "string" && value.length <= 20 && /^(?:0|-?[1-9][0-9]*)$/.test(value), "argument");
  requireThat(!Object.hasOwn(source, "constant") || source.constant === value, "constant");
  const integer = BigInt(value);
  requireThat(integer >= min && integer <= max, "argument");
  return integer;
}

function run(module, message, slot) {
  requireThat(message?.type === "run" && message.revision === revision, "protocol");
  requireThat(slot >= 0 && slot < tasks.length, "slot");
  const task = tasks[slot];
  const { args } = message;
  requireThat(Array.isArray(args) && args.length === task.args.length, "arity");
  const values = task.args.map((source, i) => argument(args[i], source));
  // A thrown host failure can leave a call-depth counter outstanding.
  // Reuse compiled code only, with fresh private globals for each invocation.
  const instance = new WebAssembly.Instance(module, { env });
  const entry = instance.exports[task.name];
  requireThat(entry.length === values.length, "arity");
  const value = entry(...values);
  requireThat(typeof value === "bigint", "result");
  return value.toString();
}

function failure(error, slot, begin) {
  const code = error instanceof Failure ? error.message : "wasm";
  self.postMessage({ type: "failure", revision, slot, code, begin, end: now() });
}

const startup = now();
try {
  const module = await prepare();
  self.onmessage = ({ data }) => {
    const begin = now();
    const slot = Number.isSafeInteger(data?.slot) ? data.slot : -1;
    try {
      const value = run(module, data, slot);
      self.postMessage({ type: "result", revision, slot, value, begin, end: now() });
    } catch (error) {
      failure(error, slot, begin);
    }
  };
  self.postMessage({ type: "ready", revision });
} catch (error) {
  failure(error, -1, startup);
}
