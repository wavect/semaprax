// What `stdin_stream_open` reads: the option `stdin`, a Uint8Array, a string, or a
// function that fills the buffer it gets and gives the number of bytes, 0 at the end.
// The input has no limit; the buffer has 4096 bytes. What the function throws is a
// failed read. `token` numbers the chunks, so a carrier names one read.
function createProgramStream(options, encoder, token) {
  const { stdin = "" } = options;
  let source = () => stdin;
  if (typeof stdin !== "function") {
    if (typeof stdin !== "string" && !(stdin instanceof Uint8Array)) {
      throw new TypeError("SEMAPRAX option stdin is not a Uint8Array, a string or a function");
    }
    // A lone surrogate has no UTF-8.
    if (typeof stdin === "string" && /\p{Surrogate}/u.test(stdin)) {
      throw new TypeError("SEMAPRAX program input is not well-formed Unicode");
    }
    const input = typeof stdin === "string" ? encoder.encode(stdin) : new Uint8Array(stdin);
    source = () => {
      let at = 0;
      return buffer => {
        const part = input.subarray(at, at + buffer.length);
        buffer.set(part);
        at += part.length;
        return part.length;
      };
    };
  }
  // `reader` is live from a good open to its drop. `chunk` is what the last good
  // read gave, and null after a failed one.
  let provider = null, reading = false, reentered = false, reader = null, handle = 0n, chunk = null, bytes = null;
  const take = result => {
    if (result.kind === "io-error") {
      chunk = null;
      return false;
    }
    const length = result.kind === "eof" ? 0 : result.chunk.byteLength;
    chunk = { token: token(), bytes: length === 0 ? new Uint8Array(0) : bytes.subarray(0, length) };
    return true;
  };
  const live = (given, readable) => {
    if (reader === null || given !== handle || (readable && chunk === null)) {
      throw new Error("SEMAPRAX stdin reader invariant");
    }
  };
  return Object.freeze({
    // Every call of `semaprax_main` starts without a reader. It reads the same bytes
    // again, but a function goes on where it was.
    begin() {
      // The read that did this fails too, as the call has lost its output.
      reentered = reading;
      if (reading) throw new Error("SEMAPRAX stdin function must not call the program");
      const read = source();
      reader = chunk = bytes = null;
      provider = createStdinStreamProvider(buffer => {
        bytes = buffer;
        reading = true;
        try {
          const length = read(buffer);
          if (reentered) throw new Error("SEMAPRAX stdin function called the program");
          return { length, eof: length === 0 };
        } finally {
          reading = false;
        }
      });
    },
    // The bytes of the present chunk, or undefined. The reader owns them.
    chunk: ({ token, length }) =>
      chunk?.token === token && chunk.bytes.length === length ? chunk.bytes : undefined,
    // Zero, which is no handle, stands for a failed read here and in `next`.
    open() {
      const opened = provider.open();
      if (!take(opened.kind === "opened" ? opened.initial : opened)) return 0n;
      reader = opened.reader;
      handle = BigInt(token());
      return handle;
    },
    next(given) {
      live(given, true);
      return take(provider.next(reader)) ? handle : 0n;
    },
    view(given) {
      live(given, true);
      const root = 0x80000000n | BigInt(chunk.token);
      return BigInt.asIntN(64, (root << 32n) | BigInt(chunk.bytes.length));
    },
    eof(given) {
      live(given, true);
      return chunk.bytes.length === 0 ? 1n : 0n;
    },
    drop(given) {
      live(given, false);
      provider.drop(reader);
      reader = chunk = null;
      return 0n;
    },
  });
}
