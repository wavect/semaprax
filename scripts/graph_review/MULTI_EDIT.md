# Bounded multi-edit packets

`edit_packet.py pack --before OLD --after NEW --multi` selects the shortest
of three encodings by byte length, in this tie order.

1. The ordinary single replacement.
2. Maximal unequal runs at matching positions for equal scalar lengths.
3. One trimmed replacement per changed line for equal LF counts.

The last two options use `spx.edits.v1` with the shape
`[schema, baseline_digest, [[start,end,text],...]]`. Offsets count Unicode
scalars in the original baseline. The end is exclusive and insertion uses
equal offsets. The digest is Base64 of the SHA-256 of the baseline bytes.
Each linear scan stops after 128 edits and discards an over-limit option.
The result need not minimize tokens or be a globally minimal diff.

## Sparse edits across line shifts

Use `edit_packet.py pack --anchored --before OLD --after NEW` to also
consider a fourth encoding. This includes the three options above.
The encoder chooses `spx.edits.v2` only if it saves bytes over all three.
It preserves their tie order. Use `--multi` with older readers.

The fourth option uses the same fields and original Unicode scalar offsets
as `spx.edits.v1`. Its canonical alignment uses complete LF-terminated
lines that occur exactly once in each input. In baseline order, keep a
longest increasing sequence of candidate positions. For each length,
replace its tail with the lowest ending position seen so far and retain
the predecessor at the time of insertion. A repeated line never serves
as an anchor. Trim common prefixes and suffixes within each remaining
gap, including the final unterminated line.

The encoder skips the new option if either file contains over 8,192 LFs,
if fewer than two edits remain or if a 129th edit is needed. The source
limit is 1 MiB per side. It builds no pairwise line matrix. The decoder
reconstructs the exact source and checks the canonical encoder for the
received schema, so saved v1 packets remain valid even if v2 is shorter.
Both [persistent sessions](SESSION.md) and cold preview use this check.
See the [measured comparison](../../docs/COMPARISON-FIFTEENTH-FOLLOW-UP.md).

The preview command accepts either format and verifies the exact baseline,
reconstructs the candidate and checks canonical re-encoding before invoking the
ordinary live review. Packets have no authority and do not replace replay.
Malformed, stale, overlapping and noncanonical packets are refused. No source
file is changed. See [local receipt replay](LOCAL_REPLAY.md) for proof checks.
