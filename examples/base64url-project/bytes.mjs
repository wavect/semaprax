// The generated binding copies each slice. Keep each per-byte call bounded
// to one group and validate the complete input before publishing any result.
function index(i) {
  return Uint8Array.of(i, 0, 0, 0);
}

function convert(runtime, source, decode) {
  if (!(source instanceof Uint8Array)) throw new TypeError("expected bytes");
  const limit = decode ? 1024 : 768;
  if (source.byteLength > limit) return {status: 1, index: limit};
  const input = new Uint8Array(source);
  if (decode) {
    const status = Number(runtime.call("base64url.status", input));
    if (status !== 0) {
      return {status, index: Number(runtime.call("base64url.error_index", input))};
    }
  }
  const size = Number(runtime.call(decode ? "base64url.web.decoded_len" : "base64url.encode_len", input));
  const output = new Uint8Array(size);
  const step = decode ? 4 : 3;
  const width = decode ? 3 : 4;
  const id = decode ? "base64url.web.decode_byte" : "base64url.web.encode_byte";
  let offset = 0;
  for (let at = 0; at < input.length; at += step) {
    const group = input.subarray(at, at + step);
    for (let i = 0; i < width && offset < size; i++) {
      const value = runtime.call(id, group, index(i));
      if (value < 0n || value > 255n) throw new RangeError("unexpected codec result");
      output[offset++] = Number(value);
    }
  }
  if (offset !== size) throw new RangeError("unexpected codec length");
  return {status: 0, bytes: output};
}

export const encode = (runtime, input) => convert(runtime, input, false);
export const decode = (runtime, input) => convert(runtime, input, true);
