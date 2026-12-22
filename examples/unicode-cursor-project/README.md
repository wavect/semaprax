# Navigate Unicode text and encode Unicode scalars

The [entry](src/app.spx) looks for the second A in `A😀A`. Starting at
scalar 1, it finds A at scalar 2 and translates that position to byte 5.
The emoji occupies four UTF-8 bytes, two UTF-16 code units and one Unicode scalar.

[The cursor module](src/cursor.spx) reads `borrow Slice<u8>` and returns
`i64`. Its Unicode operations validate the whole view, even after
finding a match. A malformed sequence anywhere gives `-2` for those operations. On valid input,
`-1` means no match, an invalid position or an invalid code point.
Both offsets and search starts are zero-based. Search includes the start.

| Stable ID | Arguments after the input | Result on success |
| --- | --- | --- |
| `unicode.count` | None | Number of scalars, including zero for an empty view |
| `unicode.byte_offset` | Scalar ordinal | Byte offset, including the end of the view |
| `unicode.scalar_offset` | Byte offset | Scalar ordinal at this boundary, including the end |
| `unicode.utf16_count` | None | Number of UTF-16 code units |
| `unicode.byte_from_utf16` | UTF-16 offset | Byte offset at this boundary, including the end |
| `unicode.utf16_offset` | Byte offset | UTF-16 offset at this boundary, including the end |
| `unicode.scalar_at` | Scalar ordinal | Unicode code point, excluding the end |
| `unicode.find` | Start ordinal, code point | First matching scalar ordinal from that start |
| `unicode.find_text` | Start ordinal, borrowed UTF-8 needle | First matching scalar ordinal from that start |

`unicode.find_text` compares a UTF-8 needle of at most 256 bytes without allocating. It returns `-3` for a longer needle, before validating either slice. Otherwise it validates both slices completely, returning `-2` if either is malformed even when a match appeared earlier. On valid text, a negative or past-end start returns `-1`. The empty needle matches any valid scalar boundary, including the end. A nonempty match starts only on a scalar boundary. Search is case-sensitive and compares Unicode scalar sequences without normalization. It validates linearly and uses at most 256 byte comparisons per input scalar, with constant auxiliary space.

The two raw operations also accept malformed input. `unicode.width`
returns its byte length and `unicode.byte_at` reads the unsigned byte at a
zero-based offset, including continuation bytes and NUL. It returns `-1`
when the offset falls outside the view.

The scan advances one validated sequence at a time in constant auxiliary
space. It compares caller positions without adding to them. Interior bytes
of a multibyte sequence have no scalar ordinal. The scanner preserves a
leading BOM, NUL and combining marks. It performs no normalization or
grapheme segmentation. For instance, e followed by a combining acute accent
counts as two scalars, while é counts as one.

## Convert editor offsets

The [AILANG editor comparison](../../docs/AILANG-THIRTY-SECOND-REVIEW.md)
shows why the unit matters. In `a😀b`, a JavaScript client locates `b`
at UTF-16 offset 3. A compiler indexing the same text by UTF-8 bytes
locates it at byte 5. Pass the exact line as the borrowed input for
line-relative offsets. Passing a whole document gives absolute offsets.

| UTF-16 offset | Byte offset | Position |
| ---: | ---: | --- |
| 0 | 0 | Before `a` |
| 1 | 1 | Before the emoji |
| 3 | 5 | Before `b` |
| 4 | 6 | End |

Calling `byte_from_utf16` with 2 would split the surrogate pair. Calling
`utf16_offset` with byte 2, 3 or 4 would split the UTF-8 sequence. Both
operations return `-1` for these positions, even though they are in range.
Malformed input takes precedence and yields `-2` even for position zero.
An empty view has one valid boundary at zero.

The web exports are `unicode.utf16_count`, `unicode.web.byte_from_utf16`
and `unicode.web.utf16_offset`. Offset arguments use a four-byte unsigned
little-endian integer. A malformed argument width yields `-1` for valid
text. To use the [query host](#ask-several-questions-with-one-text-value),
send `["a😀b",["utf16_count",["byte_from_utf16",2],["byte_from_utf16",3],["utf16_offset",5]]]`.
The ordered results are `[4,-1,5,3]`.

## Encode an integer as UTF-8

The [AiLangCore text comparison](../../docs/AILANGCORE-TEXT-REVIEW.md)
covered decoding scalar values. The inverse operation corresponds to
AiLangCore's [fromCodePoint](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/src/std/str.aos#L34-L37).
Two allocation-free operations accept signed 64-bit integers directly.

| Stable ID | Successful result |
| --- | --- |
| `unicode.scalar_width(point)` | Number of bytes in the shortest UTF-8 encoding, from 1 to 4 |
| `unicode.scalar_byte(point, index)` | Unsigned byte at the zero-based index |

Both operations return `-2` for negative points, the surrogate range
U+D800–U+DFFF or points above U+10FFFF. On a valid scalar, an invalid
index returns `-1`. For example, scalar 128578 (🙂) produces four bytes
`F0 9F 99 82`. Scalar zero produces the single byte `00`. Noncharacters
and U+FEFF retain their original scalar values.

The generated binding exposes `unicode.web.scalar_width` and
`unicode.web.scalar_byte`. Pass each number as a four-byte unsigned
little-endian array. These functions take no text argument. A malformed
point word selects `-2`. A malformed index selects `-1` for valid points.

## Reuse the source

Include `src/cursor.spx` in the sources of a [useful-data.v1
Project](../../docs/PROJECT-MANIFEST-V3.md), declare the exact bundled
dependency `std.data.json.utf8 = "=0.1.0"` as in [the manifest](semaprax.toml),
and import the functions you need by stable ID.

```text
use function @id("unicode.find") from unicode.cursor as find;
```

All numeric parameters are `i64`. The [web wrappers](src/web.spx) use
`unicode.web.` followed by the operation name, for example
`unicode.web.byte_offset`. The three operations `unicode.count`,
`unicode.utf16_count` and `unicode.width` export directly with their
original IDs. Pass ordinary `Uint8Array` inputs. Each
numeric argument travels in its own four-byte unsigned little-endian array.
Wrong lengths yield `-1` on valid text. The generated binding returns a
JavaScript `bigint`. Usual [byte and execution limits](../../docs/PORTABLE-INDEXED-BYTE-DATA-V1.md)
still apply. This is a reusable example module outside the standard catalog.

## Ask several questions with one text value

Build a fresh web package and load it with [the local query host](query.mjs).
Use Node 24, a trusted compiler in `SPX` and private scratch in `TMPDIR`.
The package includes executable JavaScript with this process's privileges.
Use a trusted directory that remains unchanged during the request.

```sh
project=examples/unicode-cursor-project
package="$TMPDIR/cursor-web"
"$SPX" build "$project" --target web -o "$package"
printf '%s' '["Aé🙂éé",["count","width",["byte",3],["find",2,233],["offset",3]]]' \
  | node "$project/query.mjs" "$package"
```

The ordered `results` are `[6,12,240,5,7]`. U+0065 followed by U+0301
contributes two scalars, while U+00E9 contributes one. The host checks
every question, instantiates one generated binding and invokes a compiled
function for each question. It reads one frame through EOF and writes one
compact JSON object with a final LF. The `request` and `wasm` fields are
SHA-256 digests prefixed with `sha256:` of the exact frame and the loaded
`app.wasm` bytes. The digests bind the request and executable module.
They confer no trust in the surrounding JavaScript.

Use an exact UTF-8 `JSON.stringify([text, questions])` frame with an
optional final LF. Text must have well-formed Unicode. A question is
`"count"`, `"width"`, `["byte", offset]`, `["offset", ordinal]`,
`["scalar_offset", offset]`, `["scalar_at", ordinal]`,
`"utf16_count"`, `["byte_from_utf16", units]`, `["utf16_offset", offset]`,
`["scalar_width", codePoint]`, `["scalar_byte", codePoint, index]`,
`["find", start, codePoint]` or `["find_text", start, needle]`. A needle must be a well-formed string of at most 256 UTF-8 bytes. Supply JSON numbers in the unsigned 32-bit
range for indices and a Unicode scalar value for the search or encoding
point. The host rejects invalid scalars before calling the binding.
Encoding questions ignore the text value and can use an empty string. The
result for a missing position, interior byte boundary or absent match is
`-1`. All results are exact JSON integers.

Each frame is at most 32,768 bytes. Text is at most 4,096 UTF-8 bytes.
Send 1–128 questions. The sum of per-question work must not exceed 32,768: ordinary questions cost the input byte length, while `find_text` costs input bytes times one plus needle bytes. A malformed request, unpaired surrogate, budget
violation, package disagreement or failed call yields exit 2 with a short
reason on stderr and no partial reply. Use the raw byte exports directly
for non-UTF-8 data.

## Check the example

From the repository root, set `SPX` to an absolute path to the trusted
compiler and `TMPDIR` to a private absolute scratch directory. Use a host
with the native C toolchain and Node 24. Run one step at a time.

```sh
export SPX TMPDIR
project=examples/unicode-cursor-project
"$SPX" query "$project" --id unicode. --json
"$SPX" test "$project"
node "$project/verify.mjs"
```

[The focused verifier](verify.mjs) checks the imported graph edges and
effects, compares formatted and relocated Project queries and expects
`SPX-T205` for a Boolean search start or scalar byte index. It runs the Project interpreter
and tests, builds and runs the native entry, then builds a web package
and executes its generated JavaScript with Core Wasm. It compares the
web operations with fatal UTF-8 decoding, code-point iteration and UTF-8
prefix lengths. It compares UTF-16 conversions with JavaScript string
lengths at every scalar boundary, checks intermediate positions and
feeds valid byte offsets back into the compiled reverse conversion.
Scalar construction is checked against `TextEncoder`
on signed boundary fixtures. The web tests also reject every surrogate
and feed the emitted bytes back through the compiled scalar decoder.
The local corpus covers valid and malformed UTF-8, including independent
substring searches and exact needle-budget boundaries across the three
execution routes. These include scalar boundary values,
missing matches, huge positions, overlong encodings, surrogates, truncated
sequences and invalid suffixes after a successful prefix match.
It also tests requests against the query host, including tampered
Wasm, malformed frames, boundary positions and unpaired surrogates.

## Use a literal in a Project entry

If the input is known when writing the program, use the [short entry](literals/app.spx)
and [borrowed text functions](literals/text.spx). They pass a view to
the same cursor. The built-in `str_len_bytes` gives the byte length.
The [test module](literals/tests.spx) calls all five functions and covers
the past-end case. A scalar count includes combining marks separately.

From the repository root set `SCRATCH` to an existing private directory.
The template shares the cursor source with the public example, so copy
that file alongside the template before checking it.

```sh
set -e
src=examples/unicode-cursor-project
dest=$(mktemp -d "$SCRATCH/literal.XXXXXXXX")
cp "$src"/literals/*.spx "$src/src/cursor.spx" "$dest/"
cp "$src/literals/semaprax.toml.in" "$dest/semaprax.toml"
semaprax fmt "$dest" --check
semaprax test "$dest"
semaprax run "$dest"
```

The example prints 6. Edit the new `app.spx` to change the operation
or the literal. This is an internal Project with an empty public export
list. Static literals are outside the public data adapter profile.
The [comparison harness](../../benchmarks/cross-language-v1/ailangcore/NUMBERS.md)
uses private native and Core Wasm emitters for this entry. For a public
Wasm binding accepting input at runtime use the original Project above.
