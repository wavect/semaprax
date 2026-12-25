// Runs one compiler-emitted test module on its declared inputs and prints the
// report that `src/declared_inputs.rs` reads. The module gets arithmetic, byte,
// text and collection functions only; nothing here answers a host operation.
const SPX_MIN = -(1n << 63n);
const SPX_MAX = (1n << 63n) - 1n;
// The browser package limits live values for its callers. Neither the
// interpreter nor a native test does, so a test gets room for all it can make.
const boundedLimit = (value, maximum, name) => name === "owned-collection-byte" ? maximum : 65536;
const runtimeTagAllocator = () => ({ take: () => 1 });

// The runtime's error for a failure with a status, such as missing memory.
class SpxSemanticFailure extends RangeError {
  constructor(domain, code, message) { super(`${message}: ${domain} code ${code}`); }
}

let memoryBytes;

function unexpected() {
  throw new Error("the module called an unused scalar import");
}

function main(path) {
  const module = new WebAssembly.Module(require("node:fs").readFileSync(path));
  const runtime = createByteDataRuntime();
  const env = { ...runtime.imports };
  // `file_read_text` is a function of the module.
  delete env.spx_file_read_text_v2;
  for (const name of ["spx_add", "spx_sub", "spx_mul", "spx_div", "spx_rem", "spx_neg", "spx_contract_fail"]) {
    env[name] = unexpected;
  }
  const { exports } = new WebAssembly.Instance(module, { env });
  memoryBytes = () => exports.memory.buffer.byteLength;
  runtime.bind({ exports: { __spx_byte_memory: exports.memory } });
  const status = exports[LAYOUT.entry]();
  // The memory can have grown, which detaches an earlier buffer.
  const { buffer } = exports.memory;

  const view = new DataView(buffer);
  const word = address => view.getUint32(address, true);
  const hex = (address, length) => "x" + Buffer.from(buffer, address, length).toString("hex");
  const lines = [];
  if (status === 0) {
    lines.push(`returned ${view.getBigInt64(LAYOUT.result, true)}`);
    for (let index = 0; index < word(LAYOUT.count); index++) {
      const file = LAYOUT.files + index * LAYOUT.slot;
      if (word(file + 16) === 0) continue;
      lines.push(`file ${hex(word(file), word(file + 4))} ${hex(word(file + 8), word(file + 12))}`);
    }
  } else if (word(LAYOUT.undeclared) !== 0) {
    lines.push(`undeclared ${hex(word(LAYOUT.undeclared + 8), word(LAYOUT.undeclared + 4))}`);
  } else {
    const markers = ["command_input", "command_output", "environment", "filesystem"]
      .map(name => exports[`__spx_${name}_status_v1`].value);
    lines.push(["status", status, exports.spx_call_depth_exceeded.value, ...markers].join(" "));
  }
  // After a failure the reader reports these as unpublished.
  for (const channel of ["stdout", "stderr"]) {
    const start = exports[`__spx_${channel}_base_v1`].value;
    lines.push(`${channel} ${hex(start, exports[`__spx_${channel}_length_v1`].value)}`);
  }
  process.stdout.write(lines.concat("end", "").join("\n"));
}

try {
  main(process.argv[process.argv.length - 1]);
} catch (error) {
  process.stderr.write(`${error}\n`);
  process.exitCode = 1;
}
