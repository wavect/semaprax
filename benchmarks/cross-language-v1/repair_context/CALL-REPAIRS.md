# Checked repairs for direct calls (#3160)

How much text does an agent exchange to recover one clean, verified module
from several misspelled calls? The earlier [Thera repair study](../../../docs/THERA-REPAIRS-REVIEW.md)
used batches of sketches. This experiment compares two SEMAPRAX interfaces
on ordinary modules. It runs no peer tool.

Run from the repository root with a trusted compiler, a writable scratch
directory and the [two pinned local tokenizers](README.md). Set `SPX` to
the absolute executable path and `scratch` to the scratch directory.

```sh
TMPDIR="$scratch" python3 -IB benchmarks/cross-language-v1/repair_context/call_repairs.py \
  --semaprax "$SPX" > "$scratch/call-repairs.json"
```

[The driver](call_repairs.py) generates 1, 6 and 16 distinct callers of
`add`. Each caller contains one `ad` or `addd`, alternating to move later
byte offsets in opposite directions. The entry invokes every caller. The
clean reference is generated independently of the replies. The driver
uses private copies of `app.spx`, requires empty stderr and verifies exact
source bytes after each file check.

* **file_sequential** uses [Diagnostic Edits v1](../../../docs/DIAGNOSTIC-EDITS-V1.md).
  It checks each diagnostic's code, path, review requirement, source and
  individual candidate digests. It takes the first fix and reruns
  `check app.spx --json` on the new bytes before taking another.
* **editor** sends the original bytes once to
  [`editor-buffer suggest 65536`](../../../docs/CANONICAL-COMMENTS-V1.md#checked-repair-suggestions).
  The response must bind the input and the complete checked result.
  The driver rebuilds the result from sorted original byte ranges in
  reverse order. No preview is needed because the edits carry the text.
* **file_combined_estimate** reuses the first and last file exchanges.
  It also reconstructs the reference using every disjoint individual fix
  from the first reply. This optimistic comparison removes the intermediate
  checks. The first reply certifies each candidate separately. It supplies
  no checked digest for their combination.

All routes must reproduce the clean reference byte for byte. Both live
routes finish with the same `check app.spx --json` on those bytes and
must receive identical verified replies. A mismatched edit, missing row,
warning or failed recheck aborts measurement.

## Counting

Each case lists actual launches in `frames` with zero-based indexes.
Each route names its frames. Do not add estimated launches to actual ones.
For each launch, count three separate messages under each vocabulary
and in UTF-8 bytes.

1. The normalized command begins with `semaprax`, uses single spaces
   between arguments and ends with LF.
2. The exact source snapshot is counted once, whether read from a file
   or stdin. Repeated file checks pay for each submitted revision.
3. The complete stdout is counted as one reply, including all NDJSON
   rows and the final LF. Exit status is checked out of band.

`total` includes all three. `held_file_total` also shows the cost when a
local tool already holds every file revision and only stdin has to travel.
This gives the file interface free local edits and both routes a free file
transfer on the final check. Neither estimate charges model reasoning,
filesystem operations, envelope overhead beyond the recorded messages,
runtime or internal verifier passes. Token counts are local estimates,
not billed usage. Compare each size and vocabulary separately. One
misspelling can cost more to batch than to fix individually.

## Results at 5b0b90a43

All three editor batches needed one proposal round and two CLI launches,
including the clean recheck. Every candidate matched the independently
authored clean module. The [receipt](call-repairs.json) includes the
executable and driver digests, pinned vocabularies and every frame.

Each cell gives o200k_base / cl100k_base tokens. The combined column uses
the optimistic two-launch estimate described above.

| Calls | File launches, sequential | File, sequential | File, combined | Editor |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 2 | 405 / 403 | 405 / 403 | 365 / 361 |
| 6 | 7 | 5,528 / 5,490 | 1,651 / 1,639 | 719 / 715 |
| 16 | 17 | 33,978 / 33,664 | 4,006 / 3,991 | 1,391 / 1,389 |

With files already held locally, one file correction costs less than
sending the buffer. At six and sixteen sites the shorter batch reply
outweighs the cost of sending the source even with that assumption.

| Calls | Held file, sequential | Held file, combined | Editor with held recheck file |
| ---: | ---: | ---: | ---: |
| 1 | 257 / 255 | 257 / 255 | 291 / 287 |
| 6 | 4,018 / 3,980 | 1,220 / 1,208 | 505 / 501 |
| 16 | 25,508 / 25,194 | 3,010 / 2,995 | 897 / 895 |
