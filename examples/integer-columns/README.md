# Decode an integer column

[The example](src/app.spx) extracts signed little-endian temperatures from
two five-byte records. The leading byte identifies each sensor. The readings
are −1 and 43, so the program returns 42.

```sh
semaprax run examples/integer-columns
semaprax test examples/integer-columns
```

To reuse [the readers](src/columns.spx), include the file in the sources of
an `owned-data-api.v1` project, declare the `std.bytes` dependency as in
[the manifest](semaprax.toml), and import by stable ID as in
[the tests](src/tests.spx). The input is a borrowed `Slice<u8>`. The caller
owns the returned `Vec<i64>` and can release the input independently.

| Field | `width` in bytes | `signed_word` |
| --- | ---: | --- |
| u16 | 2 | false |
| u32 | 4 | false |
| i32 | 4 | true |
| i64 | 8 | true |

Set `big_endian` to true for big-endian bytes and false for little-endian.

- `packed(view, width, signed_word, big_endian)` decodes the entire view.
  The byte length must be an exact multiple of the width.
- `strided(view, offset, stride, count, width, signed_word, big_endian)`
  reads `count` fields starting at byte `offset` and advancing by `stride`
  bytes. Stride must be at least the width, even for zero or one record.
  The last field may end at the final byte. No trailing padding is needed.
  With zero records the offset may equal the view length.
- For untrusted inputs, call `valid_packed` or `valid` first with the same
  arguments except byte order. Invalid calls fail a precondition before
  allocating the result or reading a field. Sizes and offsets use `usize`.
  Layout checks use subtraction and division before computing any index.

Both routes allocate exactly one result vector and fill it in input order,
with one read per field. The [vector limit](../../docs/OWNED-BOUNDED-VEC-V1.md)
is 8,192 elements. Input and execution limits of the selected profile still
apply. Use [the indexed readers](../../std/bytes/README.md) to read individual
fields or overlapping windows without allocating a vector.

## Reproduce the checks

Set `SPX` and `SPX_RLIB` to a matching SEMAPRAX executable and Rust library
from this revision. Set `TMPDIR` to a writable scratch directory. With
Python 3, Rust, a C11 compiler and Node.js available, run

```sh
python3 examples/integer-columns/verify.py
```

The verifier checks canonical source and persistent IDs, inspects ownership
and contracts in a file graph, and compares decoded elements with Python's
`int.from_bytes`. It runs generated project callers in the interpreter,
compiled C and a private Core Wasm fixture. The fixture checks vector
capacity, owner changes, cleanup and repeated entry. The interpreter also
checks which precondition rejected malformed layouts. The example exports
no public Web API.
