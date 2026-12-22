# Find byte sequences and split binary fields

`byte_search.find(input, start, needle)` finds the first occurrence of one borrowed byte slice in another, starting at an inclusive zero-based byte offset. Import its stable ID from [`byte_search.search`](src/search.spx) in a `useful-data.v1` Project. It accepts all byte values, including NUL, continuation bytes and malformed UTF-8. It does not allocate or alter either input.

The result is the first matching byte offset. It returns `-1` for a negative or past-end start or no match. An empty needle matches any start from zero through the input length inclusive. Needles longer than 256 bytes return `-2` before start validation. The maximum comparison work is 256 byte comparisons per candidate input offset; auxiliary space is constant. The ordinary Project byte and execution limits still apply.

`byte_search.web.find` exposes the operation to generated web bindings. Pass `Uint8Array` values for the input, start and needle; the start is an unsigned four-byte little-endian word. A start of any other byte length selects invalid start (`-1`), unless the needle exceeds 256 bytes (`-2`). The generated data adapter's combined input bound also applies.

## Split by a nonempty delimiter

The [AiLangCore text review](../../docs/AILANGCORE-TEXT-REVIEW.md)
separates scalar offsets from raw byte positions. AILANG's
[string split](https://github.com/sunholo-data/ailang/blob/9c6c8959b60d167857ad61da893caf8cb045e61e/std/string.ail#L75-L77)
returns strings. These SEMAPRAX functions report spans into the caller's
original binary input. No field buffers or offset arrays are allocated.

| Stable ID | Arguments | Successful result |
| --- | --- | --- |
| `byte_search.field_count` | input, delimiter | Number of fields |
| `byte_search.field_start` | input, index, delimiter | Inclusive byte offset |
| `byte_search.field_end` | input, index, delimiter | Exclusive byte offset |

Fields are numbered from zero. Each match consumes its entire delimiter
before the next search starts. Empty input yields one empty field.
Leading, adjacent and trailing delimiters preserve empty fields.
Splitting `[0, 7, 0, 0]` on `[0]` gives `[0,0)`, `[1,2)`, `[3,3)`
and `[4,4)`. Splitting `[1, 1, 1]` on `[1, 1]` gives `[0,0)` and
`[2,3)`. No Unicode decoding occurs.

Each operation returns `-2` for a delimiter over 256 bytes or `-3` for
an empty delimiter. With a valid delimiter, either offset operation
returns `-1` for a negative or missing field index. To distinguish an
empty field from a missing one, check that its offsets are nonnegative.

Use the count ID directly on web. For the offsets, call
`byte_search.web.field_start` and `byte_search.web.field_end` with
the field index encoded as a four-byte unsigned little-endian word.
Malformed index words select `-1` after delimiter validation.

A single request scans each candidate start at most once and compares
at most 256 bytes per candidate. Indexed requests restart at the beginning.
To visit every field of a large input in one pass, keep a cursor and
call `find` with the previous match offset plus the delimiter width.

## Verify

Use an existing trusted compiler, Node 24, a native C compiler and a private absolute scratch directory on the external SSD:

```sh
SPX=/absolute/existing/semaprax TMPDIR=/absolute/external/scratch \
  node examples/byte-search-project/verify.mjs
```

The verifier checks formatting, graph identities and relocation, plus
`SPX-T205` at Boolean search offsets and field indices. Plain byte
comparisons provide the search oracle and Node's `Buffer.indexOf`
provides independent field spans. Interpreter, native and fresh Core
Wasm runs cover empty slices, overlapping matches, binary values,
offset boundaries and exact and oversized delimiters. Web checks also
exercise all 256 byte values, malformed words and input preservation.
This is finite test evidence.
