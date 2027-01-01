# Bounded ZIP entry reading

Status: Partial alloc-tier package, source implementation for
[#3924](https://github.com/wavect/semaprax/issues/3924). Its focused tests passed
locally on the interpreter, native C11 and Core Wasm.

`std.zip` lists an archive and decodes one selected entry from a
`borrow Slice<u8>` the caller supplies. It is ordinary checked source with no
effects: it opens no path and writes no entry name anywhere.

Use it from an `owned-data-api.v1` project with `std.zip = "^0.1.0"` in
`[dependencies]`. [examples.spx](src/examples.spx) is a complete caller.

| Function | Result |
| --- | --- |
| `inspect(archive)` | `usize` fault code of the whole directory; 0 when every entry is listable |
| `entry_count(archive)` | `usize`, 0 for a refused archive |
| `entry_at(archive, index)` | `Entry` metadata in directory order; check `fault` first |
| `find(archive, name)` | `i64` index of the exact name bytes, or the negated fault code |
| `read(archive, index)` | `Content { data, fault }`: exactly the decoded bytes, or empty data and a fault |
| `crc32(bytes)` | `usize` CRC-32 |

The name of an entry is
`byte_range(archive, item.name_start, item.name_start + item.name_length)`.

## Faults

| Code | Meaning |
| --- | --- |
| 1 | Malformed or disagreeing record, overlapping entries, or bytes around the archive |
| 2 | A limit below is exceeded |
| 3 | ZIP64, encryption, a second disk, or a method other than stored and deflate |
| 4 | Ambiguous name: a duplicate, `a` beside `a/`, or an Info-ZIP Unicode Path field |
| 5 | Refused name |
| 6 | Malformed deflate data, or a decoded length other than the declared one |
| 7 | CRC-32 mismatch |
| 8 | No entry at that index or with that name |

A directory fault (1 to 5) refuses the whole archive. An entry above a size
limit stays listed and only its `read` gives 2.

## Limits

| Subject | Limit |
| --- | --- |
| Archive | 1,048,576 bytes |
| Directory entries | 256 |
| Name | 255 bytes |
| Compressed entry | 131,072 bytes |
| Decoded entry | 65,536 bytes |
| Name comparison | 2,097,152 units: one per pair, plus the name length when lengths match |
| Decoding | 2,097,152 units: 1,024 per block, 5,088 reserved per dynamic header, 16 per data or distance symbol, one per declared output byte |

Sizes are checked before the output is allocated. `read` allocates the declared
size and, for deflate, 1,056 bytes of tables. Each write is checked against the
declared size, and the CRC is checked before any byte is published.

## Names

Names are strict UTF-8 when the archive flags them so, and ASCII otherwise.
Control bytes, a backslash, a leading slash, and empty, `.` or `..` segments are
refused. Comparison is by exact bytes: case variants and differently normalized
Unicode are distinct names.

## Restrictions

- An archive comment is refused, as is any prefix or suffix.
- Central extra fields other than the two named above are ignored when well
  formed; local extra fields, timestamps and attributes are not interpreted.
- Every call validates the directory again. Keep the `Entry` instead of
  asking for it repeatedly.
- `read` allocates, so it cannot be called in a `while` loop (`SPX-T267`). One
  execution path admits 32 allocations and each `read` counts as up to three,
  which leaves about ten reads per path.
- The interpreter's default budget of 1,000,000 steps suits small entries.
  Raise `--max-steps` for larger ones.
- Writing archives, streaming input and other compression methods are outside
  this package.

## Local measurement

The ignored `standard_library::zip::office_document_measurement` test inspects
one five-entry archive, looks up a UTF-8 name and verifies the decoded content
of every entry. The fixture includes stored binary data, a streamed dynamic
DEFLATE entry and an empty entry. XML parsing is timed separately.

On an Apple Silicon Mac, one local debug-toolchain observation after the
correctness tests took 495 ms in the interpreter, 318 ms for a native
`-O0` process and 194 ms for a native `-O2` process. Separate native runs
reported peak RSS of 1,507,328 and 1,425,408 bytes respectively. Node took
115 ms for a process running the Core Wasm module four times. These timings
exclude compilation. Process timings include startup and are not directly
comparable to in-process execution. Only native peak RSS was measured.
