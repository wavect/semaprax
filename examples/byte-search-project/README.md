# Find a byte sequence

`byte_search.find(input, start, needle)` finds the first occurrence of one borrowed byte slice in another, starting at an inclusive zero-based byte offset. Import its stable ID from [`byte_search.search`](src/search.spx) in a `useful-data.v1` Project. It accepts all byte values, including NUL, continuation bytes and malformed UTF-8. It does not allocate or alter either input.

The result is the first matching byte offset. It returns `-1` for a negative or past-end start or no match. An empty needle matches any start from zero through the input length inclusive. Needles longer than 256 bytes return `-2` before start validation. The maximum comparison work is 256 byte comparisons per candidate input offset; auxiliary space is constant. The ordinary Project byte and execution limits still apply.

`byte_search.web.find` exposes the operation to generated web bindings. Pass `Uint8Array` values for the input, start and needle; the start is an unsigned four-byte little-endian word. A start of any other byte length selects invalid start (`-1`), unless the needle exceeds 256 bytes (`-2`). The generated data adapter's combined input bound also applies.

## Verify

Use an existing trusted compiler, Node 24, a native C compiler and a private absolute scratch directory on the external SSD:

```sh
SPX=/absolute/existing/semaprax TMPDIR=/absolute/external/scratch \
  node examples/byte-search-project/verify.mjs
```

The verifier checks formatting, graph identities and relocation, the Boolean-start `SPX-T205` diagnostic, and a shared independent byte-array oracle on the interpreter, native executable and fresh Core Wasm. Cases cover empty slices, overlapping matches, binary values, start boundaries, exact and oversized needles, malformed web words and input preservation. Wasm also checks all 256 byte values and a repeated-prefix workload. This finite corpus is not a general proof.
