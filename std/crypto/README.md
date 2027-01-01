# SHA-256 and HMAC-SHA-256

Partial alloc-tier package `std.crypto`, written in SEMAPRAX with the
[bitwise `i64` functions](../../docs/NUMERIC-FUNCTIONS-V1.md). Words are held in
`i64` and reduced to 32 bits after every addition.

This is not an audited cryptographic module. No operation, including `equal`
and `matches_hex`, is claimed to run in constant time, and nothing erases keys
or intermediate values. Do not rely on it where timing is observable by an
attacker.

Use it from an `owned-data-api.v1` project with `std.crypto = "^0.1.0"` in
`[dependencies]`.

- `sha256(data)` and `hmac_sha256(key, message)` take `borrow Slice<u8>`, for
  example `str_as_bytes(view)` or `array_as_slice(binding)`, and return the
  `Digest` record. Both can be called inside a `while` loop; bind the view before
  the loop and pass its name (`SPX-H006`).
- `equal(a, b)` compares two digests; `==` is not admitted on records.
- `matches_hex(digest, expected)` checks 64 lowercase hex digits.
- `digest_byte(digest, i)` is byte `i` of the 32, `to_hex(digest)` the 64 hex
  digits, and `hex(bytes)` the hex of at most 32,768 bytes.
- `stream_initial()` and `stream_zeros()` initialize the hash and the two
  halves of a pending block. For each borrowed chunk, call
  `stream_absorb(state, low, high, fill, chunk)` and independently call
  `stream_rest(low, high, fill, chunk, 0)` and `stream_rest(low, high, fill,
  chunk, 32)` using the old halves. Keep the resulting state and halves;
  `fill` is the prior byte count modulo 64. Finish with
  `stream_finish(state, low, high, total_bytes)`.

The caller must keep these values consistent, use `fill` in 0..63 and only
offsets 0 or 32, and preserve the zero-filled unused bytes in the pending
block. These helpers do not authenticate a supplied state. Chunk lengths and
the running total must fit checked `i64` arithmetic; the total is at most
1,152,921,504,606,846,975 bytes because finalization multiplies it by eight.
They retain the same timing and audit limitations as the one-shot functions.

[examples.spx](src/examples.spx) runs the RFC 4231 HMAC cases.

On the reference interpreter, `sha256` of a 64-byte message (two compression
blocks) costs about 32,000 steps of the default budget of 1,000,000, or about
16,000 per block. An HMAC of a short message is four blocks. Raise the budget
with `--max-steps` for programs that hash much data there.

Targets are the interpreter, native C11 and Core Wasm.
