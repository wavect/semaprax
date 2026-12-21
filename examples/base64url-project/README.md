# Unpadded Base64url

The Project encodes up to 768 bytes into at most 1,024 unpadded bytes
using letters, digits, `-` and `_`. The standard padded codec is unchanged.
`encode_len` and `encode_byte` return `-2` for oversize input. An index
outside the result returns `-1` for valid input.

| `base64url.status` | Meaning | Zero-based `base64url.error_index` |
| --- | --- | --- |
| 0 | Canonical | −1 |
| 1 | More than 1,024 encoded bytes | 1024 |
| 2 | Invalid alphabet, padding or whitespace | First bad byte |
| 3 | Length has remainder 1 modulo 4 | Final byte |
| 4 | Nonzero unused tail bits | Final byte |

On invalid input, `decoded_len` returns `-1` and `decode_byte` returns
`-2`. Both check the entire input. Use [bytes.mjs](bytes.mjs) for linear
bulk conversion with a generated web binding. Call `encode(runtime, bytes)`
or `decode(runtime, bytes)` with a Uint8Array. Success returns
`{status: 0, bytes}`. Refusal returns `{status, index}` without a partial
result. The adapter checks the whole encoded input, then sends one group
per indexed operation to bound the copies. The underlying indices use
four little-endian bytes. The web checksum walks decoded bytes in one pass
after validation.

For an owned buffer, append [the hosted helper](hosted.spx.inc) to
[the codec](src/codec.spx) in a standalone module, as in
[the verifier](verify.mjs). `decode_into` requires valid input and sufficient
capacity. It writes the decoded prefix and preserves the remaining bytes.
The owned buffer stays outside the public web interface.

## Verify

Use Node 24, a native C compiler, a trusted existing compiler and external SSD scratch:

```sh
SPX=/absolute/semaprax TMPDIR=/absolute/external/scratch \
  node examples/base64url-project/verify.mjs
```

The independent oracle compares fresh interpreter, native and Wasm execution with Node's byte conversion plus canonical re-encoding. It tests short tails, zero, all byte values on Wasm, invalid alphabet/length/tail bits, index frames, exact budgets, graph identities, relocation and a type diagnostic. It does not prove all inputs.

To compare with the separately provisioned AILANG v1.3.0 source and executable, run the following command **inside an operator-provided sandbox** that denies network and writes outside the private scratch directory:

```sh
SPX=/absolute/semaprax AILANG=/absolute/ailang \
AILANG_UPSTREAM=/absolute/pinned/ailang/source TMPDIR=/absolute/external/scratch \
  node examples/base64url-project/compare.mjs > /absolute/external/scratch/comparison.json
```

The [paired run](paired.json) used the release binary and a clean
[upstream library](https://github.com/sunholo-data/ailang/tree/9c6c8959b60d167857ad61da893caf8cb045e61e/std).
The driver checks both pins, records the Project graph revision and compares
six encodings and thirteen decodings. AILANG results use `!` followed by
canonical text for success and `?` for refusal. The receipt records the
behavior of these fixtures only.
