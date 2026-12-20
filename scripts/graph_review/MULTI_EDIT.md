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

The preview command accepts either format and verifies the exact baseline,
reconstructs the candidate and checks canonical re-encoding before invoking the
ordinary live review. Packets have no authority and do not replace replay.
Malformed, stale, overlapping and noncanonical packets are refused. No source
file is changed. See [local receipt replay](LOCAL_REPLAY.md) for proof checks.
