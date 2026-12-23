// Trusted adapter for one compiler-emitted LineV1 command. The only input is
// the private Rust pipe. Never instantiate modules supplied by a source file.
"use strict";
const { buffer } = require("node:stream/consumers");
const MAX = 65536;
const check = ok => { if (!ok) throw new Error("invalid command frame"); };

function run(frame) {
  const end = 8 + frame.readUInt32LE(0);
  const inputOffset = end + frame.readUInt32LE(4);
  check(inputOffset <= frame.length);
  const [entry, args, clock] = JSON.parse(frame.toString("utf8", 8, end));
  const module = new WebAssembly.Module(frame.subarray(end, inputOffset));
  const stdin = frame.subarray(inputOffset);
  let used = 0;
  const argv = args.map(value => {
    const bytes = Buffer.from(value, "utf8");
    const start = used;
    used += bytes.length;
    return { bytes, start };
  });
  check(argv.length <= 16 && used + stdin.length <= MAX);
  let exports, consumed = false, next = 1;
  const owned = new Map(), ranges = new Map();
  const memory = () => new Uint8Array(exports.memory.buffer);
  const view = () => new DataView(exports.memory.buffer);
  const put = (p, value) => view().setBigInt64(p, value, true);

  // The carrier holds a length in the low word. The high word identifies
  // a fixed memory root, a live owned buffer or a checked byte range.
  function decode(value) {
    const n = Number(value & 0xffffffffn);
    const hi = Number(BigInt.asUintN(64, value) >> 32n);
    check(n <= MAX);
    return { n, hi, token: hi >>> 31, id: hi & 0x7fffffff };
  }
  function base(d) {
    if (d.token) {
      const bytes = owned.get(d.id);
      check(bytes && bytes.length === d.n);
      return bytes;
    }
    check(d.hi + d.n <= 2 * MAX);
    return memory().subarray(d.hi, d.hi + d.n);
  }
  function bytes(value, rebind = false) {
    const d = decode(value);
    if (d.hi >>> 30 !== 1) return base(d);
    const p = (d.hi & 0xffff) * 8, id = (d.hi >>> 16) & 0x1fff;
    const v = view();
    check(id && p + 32 <= v.byteLength);
    check(v.getUint32(p, true) === id && v.getUint32(p + 4, true) === p);
    const root = v.getBigUint64(p + 8, true);
    const offset = v.getBigUint64(p + 16, true);
    const length = v.getBigUint64(p + 24, true);
    const prior = ranges.get(id);
    check(!prior || rebind || (prior.p === p && prior.root === root &&
      prior.offset === offset && prior.length === length));
    ranges.set(id, { p, root, offset, length });
    const data = base(decode(root));
    check(length === BigInt(d.n) && offset + length <= BigInt(data.length));
    return data.subarray(Number(offset), Number(offset + length));
  }
  function allocate(data) {
    check(owned.size < 16 && next <= 0x7fffffff && data.length <= MAX);
    const id = next++;
    owned.set(id, new Uint8Array(data));
    return BigInt.asIntN(64, ((0x80000000n | BigInt(id)) << 32n) | BigInt(data.length));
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
    spx_bytes_copy: value => allocate(bytes(value, true)),
    spx_bytes_get(value, index) {
      const data = bytes(value, index === 0n);
      return index >= 0n && index < BigInt(data.length) ? data[Number(index)] : -1;
    },
    spx_bytes_drop(value) {
      const d = decode(value);
      check(d.token && owned.get(d.id)?.length === d.n && owned.delete(d.id));
    },
    spx_bytes_as_slice(value) { bytes(value, true); return value; },
    spx_command_args_len_v1: () => BigInt(argv.length),
    // Null without a grant, and then BigInt refuses it.
    spx_command_clock_read_v1: () => BigInt(clock),
    spx_command_arg_utf8_v1(index, p) {
      const arg = argv[Number(index)];
      if (!arg) return 1;
      memory().set(arg.bytes, arg.start);
      put(p, (BigInt(arg.start) << 32n) | BigInt(arg.bytes.length));
      return 0;
    },
    spx_command_stdin_read_v1(p) {
      if (consumed) return 3;
      consumed = true;
      put(p, allocate(stdin));
      return 0;
    },
    spx_command_owned_bytes_validate_v1(value) {
      const d = decode(value);
      return d.token && owned.get(d.id)?.length === d.n ? 0 : 1;
    },
  };
  for (const imp of WebAssembly.Module.imports(module)) {
    check(imp.module === "env" && imp.kind === "function" && Object.hasOwn(env, imp.name));
  }
  exports = new WebAssembly.Instance(module, {env}).exports;
  check(memory().length === 6 * MAX);
  const result = exports["spx_data_" + Buffer.from(entry).toString("hex")]();
  check(exports.__spx_command_budget_status_v1.value === 0);
  check(exports.__spx_data_status_v1.value === 0);
  check(exports.__spx_command_input_status_v1.value === 0);
  check(exports.__spx_command_output_status_v1.value === 0);
  check(owned.size === 0 && (result === 0 || result === 1));
  const out = Number(exports.__spx_stdout_length_v1.value);
  const err = Number(exports.__spx_stderr_length_v1.value);
  check(out >= 0 && err >= 0 && out + err <= MAX);
  const header = Buffer.alloc(9);
  header[0] = result;
  header.writeUInt32LE(out, 1);
  header.writeUInt32LE(err, 5);
  const mem = memory();
  const answer = Buffer.concat([header, mem.subarray(2*MAX, 2*MAX + out),
    mem.subarray(3*MAX, 3*MAX + err)]);
  mem.fill(0, 2 * MAX);
  return answer;
}

// Let Node handle platform-specific pipe reads and wait for EOF before
// decoding. Rust can write the lengths, module and input in separate chunks.
buffer(process.stdin)
  .then(frame => process.stdout.write(run(frame)))
  .catch(() => { process.exitCode = 2; });
