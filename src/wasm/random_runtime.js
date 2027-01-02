// What `host_random_bytes` and `host_uuid_v4` draw on: the option `random`, an object
// with `maxBytes`, the budget of this instance, and optionally `fill`, a synchronous
// function that fills the Uint8Array it is given or throws. Without `fill` the source
// is the `crypto.getRandomValues` of the platform. A failure is a small number, which
// is no carrier, and never a shorter or a substituted result.
function createProgramRandom(options, encoder) {
  const grant = options.random;
  if (grant === undefined) throw new TypeError("SEMAPRAX option random is absent: __SEMAPRAX_RANDOM_MISSING__");
  if (grant === null || typeof grant !== "object") throw new TypeError("SEMAPRAX option random is not an object");
  const { maxBytes, fill } = grant;
  if (!Number.isInteger(maxBytes)) throw new TypeError("SEMAPRAX option random.maxBytes is not an integer");
  if (maxBytes < 1 || maxBytes > __SEMAPRAX_RANDOM_BUDGET__) {
    throw new RangeError("SEMAPRAX option random.maxBytes must be between 1 and __SEMAPRAX_RANDOM_BUDGET__");
  }
  let source = fill;
  if (source === undefined) {
    const platform = globalThis.crypto;
    if (typeof platform?.getRandomValues !== "function") {
      throw new TypeError("SEMAPRAX host has no crypto.getRandomValues");
    }
    source = bytes => { platform.getRandomValues(bytes); };
  } else if (typeof source !== "function") {
    throw new TypeError("SEMAPRAX option random.fill is not a function");
  }
  const INVALID_SIZE = 1n, BUDGET_EXHAUSTED = 2n, PROVIDER_FAILED = 3n;
  let remaining = maxBytes;
  // The bytes, or the failure as a bigint. An attempt is charged before the source
  // is asked, also when it fails.
  const draw = count => {
    if (count > remaining) return BUDGET_EXHAUSTED;
    remaining -= count;
    const bytes = new Uint8Array(count);
    try {
      // An asynchronous source is refused, but its eventual rejection must
      // not escape to the host's unhandled-rejection diagnostics.
      const result = source(bytes);
      if (result !== undefined) {
        if (result !== null && (typeof result === "object" || typeof result === "function")) {
          Promise.resolve(result).catch(() => {});
        }
        return PROVIDER_FAILED;
      }
      if (bytes.length !== count) return PROVIDER_FAILED;
    } catch {
      return PROVIDER_FAILED;
    }
    return bytes;
  };
  return Object.freeze({
    bytes(word, allocate) {
      const count = BigInt.asUintN(64, word);
      if (count < 1n || count > __SEMAPRAX_RANDOM_CALL__n) return INVALID_SIZE;
      const drawn = draw(Number(count));
      return typeof drawn === "bigint" ? drawn : allocate(drawn);
    },
    // RFC 9562, section 5.4: 122 random bits, version 4 and variant 10.
    uuid(allocate) {
      const drawn = draw(16);
      if (typeof drawn === "bigint") return drawn;
      const bytes = new Uint8Array(drawn);
      bytes[6] = (bytes[6] & 15) | 64;
      bytes[8] = (bytes[8] & 63) | 128;
      const digits = Array.from(bytes, byte => byte.toString(16).padStart(2, "0")).join("");
      return allocate(encoder.encode(digits.replace(/^(.{8})(.{4})(.{4})(.{4})/, "$1-$2-$3-$4-")));
    },
  });
}
