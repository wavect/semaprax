const SPX_PROGRAM_OUTPUT_LIMIT = 65536;

// Program output is staged here and leaves only after a successful call.
function createProgramOutput() {
  const empty = () => ({ stdout: new Uint8Array(0), stderr: new Uint8Array(0) });
  let staged = [[], []], total = 0, published = empty();
  const begin = () => { staged = [[], []]; total = 0; published = empty(); };
  const join = chunks => {
    const bytes = new Uint8Array(chunks.reduce((size, chunk) => size + chunk.length, 0));
    let offset = 0;
    for (const chunk of chunks) { bytes.set(chunk, offset); offset += chunk.length; }
    return bytes;
  };
  return Object.freeze({
    begin,
    // Flags: 1 is stderr, 4 has a checked budget failure.
    write(bytes, flags) {
      if (bytes.length > SPX_PROGRAM_OUTPUT_LIMIT - total) {
        if ((flags & 4) !== 0) return 72;
        throw new Error("SEMAPRAX program output limit exceeded");
      }
      if (bytes.length !== 0) { staged[flags & 1].push(bytes.slice()); total += bytes.length; }
      return 0;
    },
    publish() {
      const [stdout, stderr] = staged;
      begin();
      published = { stdout: join(stdout), stderr: join(stderr) };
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
    } catch (error) {
      programOutput.begin();
      throw error;
    }
    programOutput.publish();
    return value;
  };
  const exports = Object.freeze({ ...result.instance.exports, semaprax_main });
  return Object.freeze({
    ...result, instance: Object.freeze({ exports }), output: programOutput.read,
  });
}
