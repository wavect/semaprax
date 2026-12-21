# Parse and format signed integers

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

## Parse another radix

Use `decimal.radix_status(input, radix)` and
`decimal.radix_value_or(input, radix, fallback)` with bases 2 through 36.
After an optional sign, the input must have at least one ASCII digit
from `0`–`9`, `A`–`Z` or `a`–`z`. Each digit must be less than the radix.
Letters are case-insensitive. Leading zeros are accepted. There is no
prefix syntax, whitespace or separator handling. For example, `fF` in
base 16 is 255 and `0xff` in base 16 has status 3.

Statuses 0–5 keep their decimal meanings. Code **6** means the radix
is outside 2–36 and takes precedence over input errors. For valid radices,
an invalid byte takes precedence over a prior range failure. Any error
selects the supplied fallback. The parser derives its safe negative
accumulator threshold from the radix and signed bound. It never negates
the minimum `i64`. Each call scans in linear time and constant space.

The web exports `decimal.web.radix_status` and
`decimal.web.radix_value_or_minus_one` accept the byte slice and a
four-byte unsigned little-endian radix. Any other radix width selects
invalid radix status or the fallback −1. Both slices share the 65,536-byte
binding limit, leaving 65,532 bytes for the text. An oversized call
fails at the adapter with code 11 before parsing.

## Format another radix

Include `src/format.spx` and import `decimal.format.length` and
`decimal.format.byte` from `decimal.format`. Both accept an `i64` value
and radix 2–36. The length is 1–65 bytes. The byte function takes a
zero-based `i64` index and returns the ASCII byte as `i64`. The spelling
uses lowercase `a`–`z`, one leading minus only for a negative value, no
plus or radix prefix, and no leading zeros. Zero is `0`.

Both functions return `-2` for an invalid radix. The byte function returns
`-1` for an out-of-range index. Invalid radix takes precedence. Keeping the
magnitude nonpositive accommodates the minimum signed integer. Each byte
lookup uses constant space, up to 63 divisions to measure the length and
up to 63 more to select the digit.

The web adapters `decimal.web.format_length` and `decimal.web.format_byte`
take a signed decimal ASCII value and a four-byte unsigned little-endian
radix. The latter also takes a four-byte unsigned little-endian index.
An invalid or out-of-range decimal value returns `-3` before radix or
index checks. Malformed radix frames select `-2`. Malformed index frames
select `-1` when the value and radix are valid. The existing public
data-adapter byte limits apply.

The [formatter verifier](verify-format.mjs) compares all 35 bases and
signed extrema with JavaScript `BigInt.toString`. It reconstructs every
Wasm output byte and sends the spelling through the radix parser. It
also checks interpreter and native output bytes, independently generated
parser inputs, invalid values, bases, indices and malformed frames.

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
node "$project/verify-format.mjs"
```

[verify.mjs](verify.mjs) checks canonical formatting, stable IDs, effects,
cross-module calls and the graph revision after relocation. In scratch,
a Boolean fallback must produce `SPX-T205` at that argument. The verifier
runs the original entry and generates additional callers in a temporary
Project copy with the same parser. Expected results come from independent
integer values and explicitly classified byte sequences.

The interpreter, native executable and Core Wasm share decimal cases covering
both endpoints and their neighbours, long digit runs, malformed inputs,
mixed errors and fallback collisions. Interpreter and native callers try
both `-1` and `42` as fallbacks. The web exports `decimal.status` and
`decimal.web.value_or_minus_one` accept a `Uint8Array` and return a
JavaScript `bigint`. Wasm also checks all 256 possible second bytes after
`1` and three 65,536-byte inputs, for 307 cases in total.

The verifier generates radix spellings with JavaScript `BigInt`. All three
backends share 164 cases covering bases 2, 3, 10, 16, 35 and 36, invalid
bases, signs, mixed case, fallback collisions and malformed digits after
overflow. Wasm also checks signed boundaries and every possible second
byte in all 35 bases, malformed radix widths and the shared input limit.
