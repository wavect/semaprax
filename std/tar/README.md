# Bounded tar.gz inspection

Partial alloc-tier package. Four focused tests passed locally on macOS arm64
with the interpreter, native C11 and Core Wasm. They include independent
archive and GZIP fixtures, bounded refusals and release manifest checks.

`std.tar` decodes and writes one GZIP member, lists a TAR archive and reads
selected members from a `borrow Slice<u8>` the caller supplies. It has no
effects, opens no path and extracts nothing. Decompression uses the inflater of
[`std.zip`](../zip/README.md).

Use it from an `owned-data-api.v1` project with `std.tar = "^0.1.0"` in
`[dependencies]`. Add `std.crypto` to check digests.

| Function | Result |
| --- | --- |
| `decompress(source)` | `Content { data, fault }`: the complete decoded bytes, or empty data and a fault |
| `compress(source)` | `Content` with one deterministic GZIP member |
| `inspect(archive)` | `usize` fault code of the whole archive |
| `entry_count(archive)` | `usize`, 0 for a refused archive |
| `entry_at(archive, index)` | `Entry` in archive order; check `fault` first |
| `find(archive, path)` | `Entry` with exactly these path bytes |
| `read(archive, index)` | `Content` with a copy of one member |

A member's content is also readable in place, without a copy:
`byte_range(archive, item.content_start, item.content_start + item.size)`. Its
path is the prefix range, a slash when `prefix_length` is not zero, and the name
range.

## Check an archive incrementally

A `TarStream` (ID `std.tar.stream`) checks an archive too large to hold.
The [release inspector](../../examples/release-inspector/stream/README.md#check-a-compressed-tar-archive)
exercised this locally on native C11. Interpreter and Wasm checks for this
addition remain pending.

| Function | Result |
| --- | --- |
| `stream_open()` | An empty `TarStream` |
| `stream_push(state, input)` | The `TarStream` after the next archive bytes, in chunks of any length |
| `stream_finish(state)` | The `TarStream` after the end of the input |
| `stream_fault(state)` | `i64` fault code from 1 to 5, or 0 |
| `stream_entries(state)` | `i64` admitted members, directories included |
| `stream_bytes(state)` | `i64` sum of the admitted members' declared sizes |

Call `stream_finish` once after the last chunk. Only a zero fault after that
call accepts the archive. Truncation, a missing terminal block and a partial
final block are fault 1. The first fault sticks, does not depend on the chunk
boundaries and sets both totals to zero.

The header, path, duplicate and padding rules are those of `inspect`. Member
content is skipped. It is neither kept nor judged, and names are not reported.
Both fields of the state are opaque.

For a `tar.gz`, feed each output chunk of the incremental
[GZIP reader](../zip/README.md#reading-gzip-incrementally) to `stream_push`.
Call `stream_finish` after GZIP status 2. Keep a GZIP refusal separate from a
TAR fault, because the two codes describe different layers.

## Check a release manifest

[examples.spx](src/examples.spx) decompresses a bundle, compares the member
count with the manifest, finds each listed path and compares the SHA-256 of its
content in place. Nothing is written to disk. Count directories too: they are
members. The manifest itself must come from a source you trust.

## Faults

| Code | Meaning |
| --- | --- |
| 1 | Malformed header, checksum or padding, truncation, or data after the end of the archive |
| 2 | A limit below is exceeded |
| 3 | Unsupported GZIP method or flag, TAR variant, or member type, including links |
| 4 | Ambiguous path: a duplicate, `a` beside `a/`, or a file that is also a parent |
| 5 | Refused path |
| 6 | Malformed deflate data, wrong decoded size, a second GZIP member, or trailing bytes |
| 7 | CRC mismatch in GZIP content or header |
| 8 | No such member |

`inspect` gives 0 to 5 and refuses the whole archive. No fault publishes bytes.

## GZIP

- Exactly one member. A second member and trailing bytes, even zeros, are
  refused. The code is usually 6. The last four bytes are read as the size, so
  it is 2 when they claim more than the limit.
- Optional extra, name and comment fields are skipped and not reported. A header
  CRC is checked.
- `compress` writes stored blocks with no name and a zero timestamp. Equal input
  gives equal bytes, slightly longer than the input. It does not reduce size.

## TAR

- POSIX ustar and GNU-magic headers for regular files and directories.
- Links, devices, sparse files, pax headers, GNU long names, base-256 sizes and
  pre-POSIX archives are refused. `git archive` writes a pax header, so its
  output is refused. `tar --format=ustar` gives a supported archive.
- Two zero blocks must end the archive. Only zero blocks may follow.
- Paths are strict UTF-8. Control bytes, backslashes, a leading slash, and empty,
  `.` or `..` segments are refused. This includes the `./` prefix that
  `tar -C dir .` writes; name the members instead.
- Comparison is by exact bytes. Names that differ only in case or Unicode
  normalization are distinct.
- Mode, owner and time fields are not interpreted.

## Limits

| Subject | Limit |
| --- | --- |
| GZIP input and decoded output | 131,072 bytes each |
| `compress` input | 131,044 bytes |
| TAR archive | 1,048,576 bytes |
| Members | 256 |
| Path | 256 bytes: 155 prefix, a slash and 100 name |
| Copied member | 131,072 bytes; larger ones stay readable in place |
| Path comparison | 2,097,152 units: the shared path length, one, and both prefix lengths per pair |
| Decoding | 2,097,152 units, as in `std.zip` |
| Incremental TAR archive | 536,870,912 bytes with headers and padding |
| Incremental members and path comparison | 256 members and 2,097,152 units, as above |
| Incremental state | 128,576 bytes, allocated once by `stream_open` |

The language caps one owned byte value at 131,072 bytes. `decompress` cannot
decode a `tar.gz` whose TAR is larger, which excludes most release binaries.
Use the incremental check for those. A caller that already has the TAR bytes
can inspect up to 1 MiB.

`decompress`, `compress` and `read` allocate, so they cannot be called in a
`while` loop (`SPX-T267`). Each `decompress` counts as up to three of the 32
allocations on a path. Every TAR call validates the archive again; keep the
`Entry`. The interpreter's default 1,000,000 steps suit only small bundles; raise
`--max-steps` for larger ones.

## Regression

```sh
cargo test --locked -p semaprax --test project -- standard_library::tar::
```

It needs `clang`, `node`, `tar` and `gzip`. Archives come from the host `tar`
and `flate2`; `gzip` and `flate2` read the expected `compress` output back.
