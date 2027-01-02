# Bounded ZIP reading and export

This Partial alloc-tier package passed focused local checks for
[reading](https://github.com/wavect/semaprax/issues/3924) and
[stored export](https://github.com/wavect/semaprax/issues/4065)
on the interpreter, native C11 and Core Wasm. Python's `zipfile` reproduced
the 323-byte export fixture byte for byte.

`std.zip` lists an archive, decodes one selected entry from a
`borrow Slice<u8>` the caller supplies, and builds a new archive from supplied
names and bytes. It is ordinary checked source with no effects. It opens no path
and creates no file. Saving or sending an export is a separate step.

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
| `new_draft(entry_limit, output_limit)` | `Draft` that admits at most that many entries and archive bytes |
| `add_entry(draft, name, content)` | The `Draft` with a copy of one entry |
| `finish(draft)` | `Content { data, fault }`: exactly the archive bytes, or empty data and the first fault |

The name of an entry is
`byte_range(archive, item.name_start, item.name_start + item.name_length)`.

## Reading an entry incrementally

Use a `Stream` (ID `std.zip.stream`) to read stored and DEFLATE entries
that exceed the whole-entry limits. The [worksheet example](../../examples/worksheet-scan/)
feeds each chunk to a namespace-aware XML scanner before requesting the next.

1. Call `stream_open(archive, index, limit)` with a directory index and a
   decoded-byte budget from 1 through 16,777,215. The directory is checked here.
2. While `stream_status(cursor)` is 0 or 1, use
   `cursor = stream_next(cursor, archive, chunk)` with 1 through 32,768 bytes.
   Use the **same immutable archive** every time. Only its length is rechecked.
3. At status 1, borrow the cursor and read the half-open range
   `stream_start(cursor)..stream_end(cursor)` of its `data`. Release the
   borrow before advancing. Chunks can end early at a window boundary.
   Treat all other cursor bytes and fields as opaque. Never construct or
   alter a cursor by hand.
4. To stop after a prefix call `stream_stop(cursor)`. To validate the entry
   keep advancing, including once after the last nonempty chunk.

| Status | Meaning |
| --- | --- |
| 0 | Ready for the first request |
| 1 | Provisional bytes available |
| 2 | Compressed extent, decoded length and CRC-32 all checked |
| 3 | Intentional stop. No integrity claim, even after the last chunk |
| 4 | Refused. Read `stream_fault(cursor)` for the ZIP fault |

Statuses 2 through 4 are final. Only status 1 has a byte range. A failing
call withholds its own bytes. Earlier chunks remain provisional, so defer
publication that depends on integrity until status 2. CRC-32 detects accidental
corruption and provides no authentication.

`stream_decoded` counts bytes delivered. `stream_consumed` counts compressed
payload bytes including a partially consumed byte. The caller supplies the
whole archive, up to 1,048,576 bytes. The cursor allocates 33,896 bytes once
for the 32,768-byte sliding window, 1,056 bytes of tables and 72 bytes of
state. Calls to advance and stop make no further allocations. The decoded
limit applies to delivered bytes, so a prefix can fit even when the declared
size is larger. Trying to read beyond that limit gives fault 2.

DEFLATE work is bounded separately. Each symbol consumes at least one source
bit. Each block charges 1,024 units plus 5,088 for a dynamic header, up to
67,108,864 units per stream. Archive names remain inert throughout.

## Reading GZIP incrementally

`gzip_open`, `gzip_next` and `gzip_discard` decode one GZIP member larger than
any single buffer. The [release inspector](../../examples/release-inspector/stream/README.md#check-a-compressed-tar-archive)
exercised this locally on native C11. Interpreter and Wasm checks for this
addition remain pending.
They reuse the `Stream` type and its accessors.

| Function | Result |
| --- | --- |
| `gzip_open()` | A `Stream` waiting for input |
| `gzip_next(cursor, source, eof)` | The `Stream` after the next output, request or verdict |
| `gzip_discard(cursor)` | `i64` leading window bytes to drop, zero unless the status is 0 |

Keep an input window of 73,728 bytes and pass only its filled part as `source`.
Pass `eof` as true once no input remains beyond the window. Then act on
`stream_status(cursor)`.

| Status | Action |
| --- | --- |
| 0 | Drop `gzip_discard` leading bytes, keep the rest in order, append up to 4,096 bytes and call again. Never returned with `eof` |
| 1 | Read `stream_start..stream_end` of `data`, then call again with the identical window |
| 2 | Finished. The CRC-32 and decoded size matched and no input follows the trailer |
| 4 | Refused. Read `stream_fault(cursor)` |

At most 67,000 bytes are kept after a request, so 4,096 more always fit. Append
at least one byte or pass `eof`, otherwise the same request returns. Only the
window length is rechecked. Supplying the same bytes after status 1 is the
caller's duty. Every chunk stays provisional until status 2.

| Fault | GZIP meaning |
| --- | --- |
| 1 | Bad signature, incomplete header, bytes after the trailer, or a window of unexpected length |
| 2 | Header above 4,096 bytes, output above 536,870,912 bytes, block work above 67,108,864 units, or window above 73,728 bytes |
| 3 | Another method, or any header flag other than the file name |
| 6 | Malformed or truncated DEFLATE data, truncated trailer, or wrong decoded size |
| 7 | CRC-32 mismatch |

The cursor allocates 33,908 bytes once in `gzip_open`. Advancing allocates
nothing. The file name is skipped without interpretation. Extra fields,
comments, header CRCs and a second member are refused. `stream_consumed` stays
zero for a GZIP cursor and `stream_next` refuses one. `stream_stop` works as
above.

## Export

```text
let blank = new_draft(8usize, 4096usize);
let first = add_entry(blank, report_name, report);
let second = add_entry(first, image_name, image);
let archive = finish(second);
```

Names and contents are `borrow Slice<u8>`. Import the `Draft` type
(`std.zip.draft`) with the functions and treat its fields as opaque. The first
refusal sticks. Later `add_entry` calls change nothing, and `finish` returns its
fault with no bytes.

The same set of names and contents gives the same bytes in any insertion order.

| Subject | Value |
| --- | --- |
| Order | Unsigned byte order of complete names, for local and central records |
| Method | Stored, version 2.0, sizes and CRC in both headers, no data descriptor |
| Name encoding | UTF-8. Flag bit 11 is set only for a name that is not ASCII |
| Timestamp | 1980-01-01 00:00:00 |
| Permissions | Made by Unix. Regular file 0644, directory 0755 with the DOS directory bit |
| Extra fields, comments | None |

An archive takes 22 bytes, plus 76 bytes, two copies of the name and the content
for each entry. `output_limit` covers all of it, so a limit one byte below that
sum is refused.

A name ending in one slash is a directory and takes no content. Names follow the
rules below, and `inspect` admits every archive that `finish` publishes.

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

`finish` reports only 2, 4 and 5. Fault 5 includes an empty name and a directory
name with content.

## Whole-entry and export limits

| Subject | Limit |
| --- | --- |
| Archive | 1,048,576 bytes |
| Directory entries | 256 |
| Name | 255 bytes |
| Compressed entry | 131,072 bytes |
| Decoded entry | 65,536 bytes |
| Name comparison | 2,097,152 units: one per pair, plus the name length when lengths match |
| Decoding | 2,097,152 units: 1,024 per block, 5,088 reserved per dynamic header, 16 per data or distance symbol, one per declared output byte |
| Exported archive | `output_limit`, from 22 to 131,072 bytes |
| Exported entries | `entry_limit`, from 0 to 256 |
| Exported content | 65,536 bytes for each entry, so that `read` can decode it |
| Export name comparison | 2,097,152 units: one per pair, plus its shorter name. 256 names of up to 63 bytes always fit |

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
- Each lookup validates the directory again. Keep the `Entry` instead of
  asking for it repeatedly.
- `read` allocates, so it cannot be called in a `while` loop (`SPX-T267`). One
  execution path admits 32 allocations and each `read` counts as up to three,
  which leaves about ten reads per path.
- The interpreter's default budget of 1,000,000 steps suits small entries.
  Raise `--max-steps` for larger ones.
- An export counts as two allocations and 262,144 bytes, whatever its limits.
  One execution path admits 2,097,152 bytes, so at most eight exports. Only
  `new_draft` and `finish` allocate.
- Exports are not compressed. A file `a` beside an entry `a/b` is not refused,
  nor are names that collide only on a case-insensitive file system.
- ZIP archives must be supplied whole. Only GZIP accepts input in pieces.
  Streaming output and other compression methods are outside this package.

## Export checks

`standard_library::zip::exports_are_byte_identical_on_every_engine` compares
checked exports with a literal archive on the interpreter, native C11 and Core
Wasm, then reads them with `std.zip`. That archive holds a report, an empty file
and a binary attachment with a non-ASCII path: 13 content bytes in 323.
`export_fixture_matches_python_zipfile` needs `python3`. Its standard `zipfile`
reads the same literal and must write identical bytes from the same entries. The
ignored `export_measurement` prints timing and native peak memory.

The tests do not reach the largest output, content, entry count or comparison
work.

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
