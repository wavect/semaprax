// Trusted adapter for one compiler-emitted Filesystem I/O v1 command. It asks
// the CLI for each read over its private pipes. `node:fs` serves only the two
// inherited descriptors; no path is ever opened here.
"use strict";
const { readSync, writeSync } = require("node:fs");
const MAX = 65536;
const check = ok => { if (!ok) throw new Error("invalid command frame"); };

function receive(length) {
  const data = Buffer.alloc(length);
  for (let at = 0; at < length;) {
    const count = readSync(0, data, at, length - at, null);
    check(count > 0);
    at += count;
  }
  return data;
}
function send(data) {
  for (let at = 0; at < data.length;) {
    const count = writeSync(1, data, at, data.length - at, null);
    check(count > 0);
    at += count;
  }
}
function message(tag, ...words) {
  const data = Buffer.alloc(1 + 4 * words.length);
  data[0] = tag;
  words.forEach((word, index) => data.writeUInt32LE(word, 1 + 4 * index));
  return data;
}

function run() {
  const lengths = receive(8);
  const entry = receive(lengths.readUInt32LE(0));
  const module = new WebAssembly.Module(receive(lengths.readUInt32LE(4)));
  let exports, next = 1;
  const owned = new Map();
  const memory = () => new Uint8Array(exports.memory.buffer);
  const view = () => new DataView(exports.memory.buffer);

  // The carriers of policy_wasm.cjs: a length in the low word, and above it a
  // memory root, a live owned buffer or a checked byte range.
  const carrier = (root, length) =>
    BigInt.asIntN(64, (BigInt(root >>> 0) << 32n) | BigInt(length >>> 0));
  function base(hi, length) {
    if (hi >>> 31) {
      const data = owned.get(hi & 0x7fffffff);
      check(data && data.length === length);
      return data;
    }
    const all = memory();
    check(hi + length <= all.length);
    return all.subarray(hi, hi + length);
  }
  function bytes(value) {
    const length = Number(value & 0xffffffffn);
    const hi = Number(BigInt.asUintN(64, value) >> 32n);
    check(length <= MAX);
    if (hi >>> 30 !== 1) return base(hi, length);
    const p = (hi & 0xffff) * 8, id = (hi >>> 16) & 0x1fff;
    const v = view();
    check(id && p + 32 <= v.byteLength);
    check(v.getUint32(p, true) === id && v.getUint32(p + 4, true) === p);
    const root = v.getBigUint64(p + 8, true);
    const offset = v.getBigUint64(p + 16, true);
    check(v.getBigUint64(p + 24, true) === BigInt(length));
    const size = Number(root & 0xffffffffn), rootHi = Number(root >> 32n);
    check(size <= MAX && rootHi >>> 30 !== 1);
    const data = base(rootHi, size);
    check(offset + BigInt(length) <= BigInt(data.length));
    return data.subarray(Number(offset), Number(offset) + length);
  }
  function allocate(data) {
    check(owned.size < 64 && next <= 0x7fffffff && data.length <= MAX);
    const id = next++;
    owned.set(id, new Uint8Array(data));
    return carrier(0x80000000 | id, data.length);
  }
  function store(value, index, values) {
    check(Number(BigInt.asUintN(64, value) >> 63n) === 1);
    const data = bytes(value);
    check(index >= 0n && index + BigInt(values.length) <= BigInt(data.length));
    check(values.every(byte => byte >= 0 && byte <= 255));
    data.set(values, Number(index));
    return value;
  }
  // One byte, or a copy of `width` bytes that reads zero past its source.
  function choose(value, index, one, source, selector, width, wide) {
    const bits = BigInt.asUintN(64, selector);
    if (!(bits >> 63n)) return store(value, index, [one]);
    const start = bits & ((1n << (wide ? 62n : 63n)) - 1n);
    const count = wide && (bits >> 62n) & 1n ? 48 : width;
    const from = bytes(source);
    return store(value, index, Array.from({ length: count }, (_, step) => {
      const at = start + BigInt(step);
      return at < BigInt(from.length) ? from[Number(at)] : 0;
    }));
  }
  function checked(n) {
    check(n === BigInt.asIntN(64, n));
    return n;
  }
  const env = {
    spx_add: (x, y) => checked(x + y),
    spx_sub: (x, y) => checked(x - y),
    spx_mul: (x, y) => checked(x * y),
    spx_div: (x, y) => checked(x / y),
    spx_rem: (x, y) => { checked(x / y); return x % y; },
    spx_neg: x => checked(-x),
    spx_contract_fail: () => check(false),
    spx_bytes_copy: value => allocate(bytes(value)),
    spx_bytes_get(value, index) {
      const data = bytes(value);
      return index >= 0n && index < BigInt(data.length) ? data[Number(index)] : -1;
    },
    spx_bytes_drop(value) {
      const hi = Number(BigInt.asUintN(64, value) >> 32n);
      bytes(value);
      check(hi >>> 31 && owned.delete(hi & 0x7fffffff));
    },
    spx_bytes_as_slice(value) { bytes(value); return value; },
    spx_bytes_zeroed(length) {
      check(length >= 0n && length <= BigInt(MAX));
      return allocate(Buffer.alloc(Number(length)));
    },
    spx_bytes_set: (value, index, byte) => store(value, index, [byte]),
    spx_bytes_set5: (value, index, ...five) => store(value, index, five),
    spx_bytes_set1_or5: (value, index, one, source, selector) =>
      choose(value, index, one, source, selector, 5, false),
    spx_bytes_set1_or6_or48: (value, index, one, source, selector) =>
      choose(value, index, one, source, selector, 6, true),
    // The module imports the command table, and the profile never calls it.
    spx_command_args_len_v1: () => check(false),
    spx_command_arg_utf8_v1: () => check(false),
    spx_command_stdin_read_v1: () => check(false),
    spx_command_owned_bytes_validate_v1(value) {
      const hi = Number(BigInt.asUintN(64, value) >> 32n);
      const data = hi >>> 31 ? owned.get(hi & 0x7fffffff) : undefined;
      return data && data.length === Number(value & 0xffffffffn) ? 0 : 1;
    },
    spx_filesystem_read_v1(root, length, pathLength, max, out) {
      const path = bytes(carrier(root, length));
      check(pathLength >= 0 && pathLength <= path.length && max >= 0 && max <= MAX);
      send(Buffer.concat([message(1, pathLength, max), path.subarray(0, pathLength)]));
      const answer = receive(8);
      const code = answer.readUInt32LE(0), size = answer.readUInt32LE(4);
      check(code <= 7 && size <= max && (code === 0 || size === 0));
      if (code !== 0) return code;
      view().setBigInt64(out, allocate(receive(size)), true);
      return 0;
    },
    spx_filesystem_write_new_v1: () => 6,
  };
  for (const imp of WebAssembly.Module.imports(module)) {
    check(imp.module === "env" && imp.kind === "function" && Object.hasOwn(env, imp.name));
  }
  exports = new WebAssembly.Instance(module, { env }).exports;
  const result = exports["spx_data_" + entry.toString("hex")]();
  const status = exports.__spx_data_status_v1.value;
  const file = exports.__spx_filesystem_status_v1.value;
  check(owned.size === 0);
  if (status !== 0) return message(3, file >= 0 && file <= 7 ? file : 0);
  check(file === 0 && (result === 0 || result === 1));
  return message(2, result);
}

try {
  send(run());
} catch {
  process.exitCode = 2;
}
