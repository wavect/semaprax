const SPX_PROGRAM_OUTPUT_LIMIT = __SEMAPRAX_OUTPUT_LIMIT__;

// Program output is staged here and leaves only after a successful call. The module
// gathers short writes, and `texts` gives them by channel.
function createProgramOutput(texts, orNone) {
  const empty = () => ({ stdout: new Uint8Array(0), stderr: new Uint8Array(0) });
  // One buffer for each channel: many short writes must not be as many objects.
  const channel = () => ({ bytes: new Uint8Array(0), length: 0 });
  let staged = [channel(), channel()], total = 0, published = empty();
  const begin = () => {
    staged = [channel(), channel()];
    total = 0;
    published = empty();
    texts.clearOutput();
  };
  const stage = (bytes, number) => {
    if (bytes.length > SPX_PROGRAM_OUTPUT_LIMIT - total) return 72;
    const to = staged[number], length = to.length + bytes.length;
    if (length > to.bytes.length) {
      const grown = new Uint8Array(Math.max(length, Math.min(to.bytes.length * 2, SPX_PROGRAM_OUTPUT_LIMIT), 4096));
      grown.set(to.bytes.subarray(0, to.length));
      to.bytes = grown;
    }
    to.bytes.set(bytes, to.length);
    to.length = length;
    total += bytes.length;
    return 0;
  };
  // The module counts what it gathers, so there is room for it here.
  const take = number => {
    if (stage(texts.takeOutput(number), number) !== 0) throw new Error("SEMAPRAX program output invariant");
  };
  return Object.freeze({
    begin,
    // Flag 1 is stderr. The module releases its owners and reports a refusal.
    // `bytes` may be a view of module memory; this copies them.
    write(bytes, flags) {
      take(flags & 1);
      return stage(bytes, flags & 1);
    },
    // Whether the host had memory for what the module still held.
    publish() {
      if (!orNone(false, () => { take(0); take(1); return true; })()) return false;
      const [stdout, stderr] = staged;
      begin();
      published = {
        stdout: stdout.bytes.subarray(0, stdout.length),
        stderr: stderr.bytes.subarray(0, stderr.length),
      };
      return true;
    },
    read: () => Object.freeze({ stdout: published.stdout.slice(), stderr: published.stderr.slice() }),
  });
}

// `output()` returns what the last call of `semaprax_main` wrote; a failed
// call wrote nothing.
function printingInstance(result, programOutput) {
  const main = result.instance.exports.semaprax_main;
  const semaprax_main = () => {
    programOutput.begin();
    let value;
    try {
      value = main();
      // Without memory for all of the output the call fails as in a write.
      if (!programOutput.publish()) {
        throw new SpxSemanticFailure("semaprax.allocation.v1", 1, "SEMAPRAX host has no memory for a value");
      }
    } catch (error) {
      programOutput.begin();
      throw error;
    }
    return value;
  };
  const exports = Object.freeze({ ...result.instance.exports, semaprax_main });
  return Object.freeze({
    ...result, instance: Object.freeze({ exports }), output: programOutput.read,
  });
}
