# Follow diagnostic occurrences through a repair

When two bindings both trigger `SPX-T232`, a [code set](REPAIR_CHECK.md)
looks the same after one is fixed. The local [repair history
tool](repair_chain.py) gives each observation a number, follows unchanged
spans and shows which errors appeared after each edit. It works on
standalone buffers, without project resolution or write authority.

## Run and replay

Supply one to sixteen UTF-8 snapshots in revision order and a trusted
compiler at an absolute path. Use Python 3.11 or newer. Keep the report
separate from all inputs.

```sh
tool=scripts/graph_review/repair_chain.py
python3 -I -B "$tool" --compiler "$SPX" --suggest a.spx b.spx > "$TMPDIR/history.json"
python3 -I -B "$tool" --compiler "$SPX" --suggest a.spx b.spx --verify "$TMPDIR/history.json"
```

Exit 0 means the last supplied buffer passed. Exit 3 means it was rejected,
even if the optional preview passed. Both produce the complete report.
Exit 1 is a refusal with empty stdout, including a stale replay. Argument
errors exit 2. A replay repeats every live check with the same options and
requires exactly the saved bytes. Buffer and tool identities are rechecked
before output. These reads cannot detect changes reverted between reads.

## Read the history

The `semaprax.repair-chain.v1` report binds the compiler and Python tools.
Each step includes the source digest, a digest of the complete canonical
check projection including messages, the check status, and the number
of observations remaining, including warnings. The compact history
records changes once.

- `new` rows contain `[id, code, severity, start, end]`. IDs begin at one.
  Offsets are half-open UTF-8 byte ranges in the current snapshot.
- `edges` gives the lengths in bytes of the stable prefix and suffix
  compared with the previous snapshot, initially empty. A prefix span
  keeps its offsets. A suffix span moves by the byte length difference.
- `touched` lists old IDs whose spans cannot be placed reliably.
- `absent` lists old IDs with a stable location but no matching observation.
  All other prior IDs continue. A match needs the same code, severity,
  message and mapped span. Identical duplicates match once each in order.

Each transition assumes one contiguous replacement, maximizing retained
Unicode scalar values. For ties only the prefix and suffix common to every
optimal placement count. Deleting one of two adjacent identical characters
can touch both observations. Empty spans on an edit boundary also count as
touched. Multiple separate edits may touch the entire region between them.
A new observation can be an old problem exposed by a parser recovery.
None of these categories identifies the cause of an error or proves a fix.

In the [two-binding regression](test_repair_chain.py), the first snapshot
has two `SPX-T232` errors at `[60,63)` and `[77,78)`. Inserting `u8` at
byte 63 leaves ID 1 absent and ID 2 at `[79,80)`. The preview inserts
`u8` at byte 80 and passes with ID 2 absent. Another case fixes a comment,
exposing a return type error that still blocks acceptance.

## Preview a suggestion

`--suggest` requests [checked compiler
edits](../../docs/CANONICAL-COMMENTS-V1.md#checked-repair-suggestions)
only on the last supplied snapshot. The tool rebuilds the proposal by
streaming unchanged original byte ranges and replacements in ascending
order. It checks bounds, separation, UTF-8 boundaries, edit codes and the
candidate digest. It asks the compiler to regenerate the complete preview
from the original and both digests, requires exact bytes, checks the
rebuilt buffer independently and compares warning counts. Only a checked
proposal adds a `preview` step. A refused suggestion offers no partial
edits. Successful checking alone cannot establish intended behavior.
Suggested replacements can include source literals. Treat reports as
private source data.

The limits are 262,144 bytes per snapshot, 8,192 diagnostics per check,
128 characters per code, 65,536 requested bytes for suggestions, 128 edits
over 12 compiler rounds and 16 MiB per compiler reply and final report.
The [existing adapter](repair_check.py) gives each invocation 60 seconds
and reads from temporary files. Use private scratch storage and a trusted
compiler. The read bound does not limit the child's disk writes.

Run the focused checks with `SPX` and `TMPDIR` set in the environment.

```sh
python3 -B -m unittest discover -s scripts/graph_review -p test_repair_chain.py -v
```
