# Parse a signed decimal byte slice

The [entry](src/app.spx) reads the field between the commas in `,-1,`.
It returns `0` if parsing succeeds and the result equals `-1`.

Include [src/parse.spx](src/parse.spx) in the sources of a
[`useful-data.v1` Project](../../docs/PROJECT-MANIFEST-V3.md).
The module needs no dependencies or capabilities. Import either operation
by its stable ID.

```text
use function @id("decimal.status") from decimal.parse as status;
use function @id("decimal.value_or") from decimal.parse as value_or;
```

Both operations take a `borrow Slice<u8>` and return `i64`.
`status(input)` reports the outcome. `value_or(input, fallback)` returns
the parsed integer on success and the caller's `i64` fallback on every error.
Any fallback can also be a valid result. For example, with fallback `-1`
both `-1` and `-1x` yield `-1`. Their statuses are `0` and `3` respectively.
Use the same immutable view for both calls when the distinction matters.

## Grammar and errors

The entire input must match ASCII `[+-]?[0-9]+`. Leading zeros are allowed
and every signed spelling of zero gives zero. Whitespace, separators, NUL,
non-ASCII digits and arbitrary high bytes are invalid. No UTF-8 decoding
or trimming occurs.

| Status | Meaning | Example |
| --- | --- | --- |
| 0 | Success in the inclusive signed 64-bit range | `+007`, `-9223372036854775808`, `9223372036854775807` |
| 1 | Empty view | Zero bytes |
| 2 | Sign alone | `+` or `-` |
| 3 | Invalid syntax | `9223372036854775808x` |
| 4 | Above maximum | `9223372036854775808` |
| 5 | Below minimum | `-9223372036854775809` |

Syntax takes precedence over range. Each call scans once in linear time
and constant auxiliary space. After a range failure the scanner stops
updating the accumulator and continues checking digits until the end or
the first invalid byte.

The accumulator holds the negative of the magnitude. Before computing
`acc * 10 - digit`, the scanner rejects prefixes below
`-922337203685477580`. At equality the largest allowed next digit is
`8` for negative input and `7` otherwise. These checks protect both
arithmetic operations. Only successful, nonnegative inputs need a final
negation, so the minimum integer never needs a positive counterpart.
The usual [byte](../../docs/PORTABLE-INDEXED-BYTE-DATA-V1.md) and
execution limits still apply.

## Reproduce the checks

From the repository root, set `SPX` to an absolute path to the trusted
compiler and `TMPDIR` to a private absolute scratch directory. The verifier
uses Node 24 and a native C toolchain. It runs the fresh executable and
the generated JavaScript binding with Core Wasm.

```sh
export SPX TMPDIR
project=examples/signed-decimal-project
"$SPX" test "$project"
node "$project/verify.mjs"
```

[verify.mjs](verify.mjs) checks canonical formatting, stable IDs, effects,
cross-module calls and the graph revision after relocation. In scratch,
a Boolean fallback must produce `SPX-T205` at that argument. The verifier
runs the original entry and generates additional callers in a temporary
Project copy with the same parser. Expected results come from independent
integer values and explicitly classified byte sequences.

The interpreter, native executable and Core Wasm share 48 cases covering
both endpoints and their neighbours, long digit runs, malformed inputs,
mixed errors and fallback collisions. Interpreter and native callers try
both `-1` and `42` as fallbacks. The web exports `decimal.status` and
`decimal.web.value_or_minus_one` accept a `Uint8Array` and return a
JavaScript `bigint`. Wasm also checks all 256 possible second bytes after
`1` and three 65,536-byte inputs, for 307 cases in total.
