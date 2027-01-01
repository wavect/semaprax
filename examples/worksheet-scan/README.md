# Read the first worksheet rows

[worksheet.spx](src/worksheet.spx) scans the supplied archive for
`xl/worksheets/sheet1.xml`. It feeds each [ZIP chunk](../../std/zip/README.md#reading-an-entry-incrementally)
to the [XML scanner](../../std/xml/README.md#scanning-supplied-chunks)
without creating files. The caller keeps the archive immutable. The example
checks the spreadsheet namespace and the first two selected row numbers.
It assumes these rows are numbered 1 and 2. It does not interpret formulas,
resolve workbook relationships or extract cell values.

With a compiler that bundles these package sources, run from the repository root.

```sh
semaprax run examples/worksheet-scan --max-steps 160000000
semaprax test examples/worksheet-scan --max-steps 160000000
python3 -B examples/worksheet-scan/verify.py /path/to/semaprax
```

The first two commands use a small stored worksheet with a foreign row.
The Python check uses a temporary Project containing the checkout's package
sources. It needs a C compiler and Node. Use `--group faults`, `--group 68`
or `--group 136` to select a group and `--engine interpreter`, `--engine native`
or `--engine wasm` to select an engine. The printed case index identifies a
failing comparison within that group. Fixture hex is limited to 8,192 archive
bytes and is generated locally from known inputs.

## Result and limits

`worksheet(archive, take, chunk, limit)` stops after `take` matches. Use zero
to check the whole entry. A positive result packs four decimal fields into one
integer for cross-engine comparison.

| Field | Width | Meaning |
| --- | ---: | --- |
| Status | 1 | 3 for a provisional prefix, 2 for a complete document with a verified ZIP CRC |
| Matches | 5 | Rows selected, at most 99,999 |
| Consumed | 6 | Compressed payload bytes consumed, rounded up to a byte |
| Decoded | 6 | Bytes delivered to the scanner, including chunk read-ahead |

A negative result gives the negated ZIP fault, −100 minus the XML fault,
−200 for unexpected row numbers or −201 if the cursor storage changed.
A count that cannot fit its field gives −2. The XML scanner permits 999,999
document bytes, 16 levels and 2,048 retained source bytes. Longer individual
constructs can be refused. The two owned buffers are allocated before the loop.
The program checks their byte lengths while both are live. They hold 33,896
ZIP bytes and 3,479 XML bytes throughout. This measures peak retained cursor
storage only. The caller's archive, test harness, stack and runtime overhead
are excluded.

## Local measurements

Python generated two XLSX workbooks with identical rows and different tails
of XML comments. Its independent `zipfile` and `ElementTree` reader checked
the row identities and fixture values. The SEMAPRAX reader compared row
identities. The expected compressed prefix came from feeding raw DEFLATE
one byte at a time to zlib. Each engine agreed with these counts on this Mac
using the local debug compiler from b45f1b03bb and the updated library sources.
Compression sizes can vary with the local zlib version.

| XML bytes | Request | Chunk | Consumed | Decoded | Peak cursor bytes |
| ---: | --- | ---: | ---: | ---: | ---: |
| 69,915 | First two rows | 17 | 211 | 272 | 37,375 |
| 69,915 | Complete | 4,093 | 429 | 69,915 | 37,375 |
| 139,547 | First two rows | 17 | 223 | 272 | 37,375 |
| 139,547 | Complete | 4,093 | 630 | 139,547 | 37,375 |

The ten smaller cases include a one-byte chunk, invalid chunk size, decoded
budget exhaustion, truncated and damaged directory records, an invalid
DEFLATE header, a changed first row and a changed tail. The changed tail
permits a prefix but fails complete verification with fault 7.
