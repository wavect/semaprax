// The imports of a module that prints only literals and `i64` values. Both append
// to the staged output of the running call, or end the call when it is over the
// budget or the host has no memory for it.
function printCalls(programOutput, orNone) {
  // Reused by every call, since `write` copies what it takes.
  const bytes = new Uint8Array(24), word = new DataView(bytes.buffer);
  const pieces = Array.from({ length: 21 }, (_, length) => bytes.subarray(0, length));
  const write = orNone(37, programOutput.write);
  const stage = (length, stream) => {
    const status = write(pieces[length], stream);
    if (status !== 0) imports.env.spx_contract_fail(status);
  };
  return {
    // The lowest `count % 16` bytes of `value`, the lowest first. Bit 4 is stderr.
    spx_print_literal_v1: (value, count) => {
      word.setBigInt64(0, value, true);
      stage(count & 15, count >> 4);
    },
    // At most 20 characters, all of them ASCII.
    spx_print_i64_v1: (value, stream) => {
      const digits = value.toString();
      for (let index = 0; index < digits.length; index++) bytes[index] = digits.charCodeAt(index);
      stage(digits.length, stream);
    },
  };
}
