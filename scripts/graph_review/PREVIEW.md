# Preview proof changes before applying a repair

Use `preview_edit.py` with two trusted source snapshots. This local CLI
does not edit source, apply patches or authorize publication. A lost
proof, a newly observed failure and a broken promise answer different
questions. Read the proof and compatibility decisions independently.

Provide absolute paths to a trusted Python environment with `z3-solver`
5.5.0.0, a trusted compiler and a private scratch directory on the build
volume. Run each command separately from the repository root.

```sh
review_edit() {
  "$PYTHON" -I -B scripts/graph_review/preview_edit.py \
    --compiler "$SPX" --scratch "$SCRATCH" --profile "$PROFILE" \
    --before "$BEFORE" --after "$AFTER" "$@"
}
PROFILE=body
review_edit > "$SCRATCH/preview.json"
review_edit --verify "$SCRATCH/preview.json" --compact --max-bytes 2048
```

An exit of 3 or 4 still returns a report. Reserve a fresh output path.
`--verify` accepts only the recomputed full report. An edited receipt,
another profile, a changed source or tool, or a response that exceeds
the budget causes refusal. Each side is proved independently, then
recompiled to compare the graph hash and revision. The driver rechecks
input bytes and tool digests before returning. Hashes assume trusted
tools and a stable filesystem. They cannot rule out edit-and-restore races.

| Profile | Scope | Contract comparison |
| --- | --- | --- |
| [body](BODY_PROOF.md) | Pure scalar body proofs | [Old versus new](AGAINST.md) for the supported order fragment |
| [calls](CALL_PROOF.md) | Local calls and concrete instances | Unchecked |
| [induction](INDUCTION.md) | Scalar recursive components | Unchecked here. For baseline analysis use [recursive repair](INDUCTION.md). |
| [templates](TEMPLATES.md) | Parametric equality templates | Unchecked |

| Exit | Decision |
| --- | --- |
| 0 | `clear`. The candidate proved, the baseline comparison was compatible and no obligation lost proof or disappeared. |
| 2 | Refusal. The command could not construct or authenticate a complete preview. |
| 3 | `refuted`. The candidate has a refuted obligation or the contract comparison found a break. |
| 4 | `review`. The comparison is unchecked or inconclusive, the proof is incomplete, or a proof was lost or removed without a decisive failure. |

An edit may replace a clause with a logically equivalent one. Even a
compatible replacement can require review because the original obligation
was removed. An unchanged failing obligation remains a failure even when
the difference contains no rows. Inspect the two proof summaries first.

## Reading the evidence

The full report embeds both engine receipts, the relation comparison
and the obligation changes. Each obligation belongs to a persistent
declaration or to a template and concrete type tuple. A clause matches
by phase and expression structure after replacing parameter and result
references with slots and dropping expression positions and transient IDs.
This comparison is syntactic. A changed condition yields a removal and an
addition. Reordering distinct clauses can yield a move. A line shift alone
does not remove an obligation. Repeated identical shapes retain their
multiplicity. Ambiguous changes in their indices refuse. Domain and body
safety are structural obligations for each owner. Recursive edges match by
call shape. A missing template inventory cannot establish a clean edit.

For induction the comparison first reconstructs each function's call sites
from its body in graph order. Each site must have a unique ID across the
module. The report must cover every function and every obligation in order.
The callee and the edge index must agree with the graph. A call within a
recursive component needs a decrease check and a call outside it needs a
dependency check. An inconsistent inventory stops the comparison.

A proved obligation becoming anything else is `lost`. The reverse is
`recovered`. These take precedence over index changes. Inspect the
underlying status and reason. A blocked downstream check or unsupported
measure is distinct from a replayed failure. Template witnesses are
abstract equivalence classes. A replay in a full engine receipt has the
scope and bounds of that engine.

An [induction replay](INDUCTION.md#receipts) belongs to its function and
may show a failure in a deeper call. The full preview retains it in the
corresponding function row on each side. Its presence or a change to that
trace alone does not change any obligation. A replay recorded directly
on an obligation still participates in comparing that obligation. The
preview decision continues to use the full candidate proof status.

Compact reports include the full receipt digest, profile, decision, both
proof statuses and contract decision. Missing counts mean zero. Missing
`changes`, `findings` and `incomplete` mean empty lists. Each change gives
the kind, owner, phase, old endpoint and new endpoint. An endpoint gives
the clause index and status, followed where relevant by a reason and
witness. A null endpoint means absence. Findings give the declaration,
breaks and unresolved checks. Use the full report for replay details and
contract witnesses.

For another independent observation, [run generated trials](TRIALS.md).
For changes to filesystem effects, [compare reachable edges](TOPOLOGY.md).
The [Vera comparison](../../docs/VERA-EDIT-REVIEW.md) shows cases where
the proof and relation answers differ.

## Preview a replacement against a cached baseline

`edit_packet.py pack` represents the change as one replacement. This
is useful when an agent already has the old buffer. The receiving tool
still reads and checks the entire baseline and candidate. For distant
edits the replacement includes unchanged text between the outer changes.

```sh
packet=scripts/graph_review/edit_packet.py
"$PYTHON" -I -B "$packet" pack --before "$BEFORE" --after "$AFTER" > "$SCRATCH/edit.json"
"$PYTHON" -I -B "$packet" preview --before "$BEFORE" --packet "$SCRATCH/edit.json" \
  --compiler "$SPX" --scratch "$SCRATCH" --profile "$PROFILE" --compact
```

The canonical compact JSON array ends in one LF. Its elements are
`spx.edit.v1`, standard padded Base64 of the entire SHA-256 digest of
the original bytes, zero-based start, exclusive end and replacement
text. Offsets count Unicode code points in the unnormalized UTF-8 input.
The encoder takes the longest common prefix first, then the longest
nonoverlapping suffix. It preserves CRLF, characters outside the BMP
and combining sequences. Each source is bounded to one MiB.

A wrong digest, invalid range or noncanonical encoding refuses before
compilation. The digest identifies a baseline and carries no authority.
The receiver reconstructs both snapshots in private scratch and checks
the hashes of both sources in the proof. Exit codes and receipt bytes
are the same as for the original preview. `--verify` still takes a full
proof receipt. No command applies the edit to the source file.

## Pack a compact reply for an agent

Use [preview_wire.py](preview_wire.py) on a canonical compact response
when both sides understand the versioned format. Keep the original verifier
exit status and its full receipt separately. Packing and unpacking only
transcode data. Their success does not establish a proof.

```sh
"$PYTHON" -I -B scripts/graph_review/preview_wire.py pack < "$COMPACT" > "$SCRATCH/agent.json"
"$PYTHON" -I -B scripts/graph_review/preview_wire.py unpack < "$SCRATCH/agent.json" > "$SCRATCH/restored.json"
cmp "$COMPACT" "$SCRATCH/restored.json"
```

One line contains a canonical UTF-8 JSON array. In order its fields are
`"p1"`, the original status string, four flags, the unchanged count and
the full 32-byte receipt digest encoded as standard Base64 without padding.
The optional final three arrays are changes, findings and incompleteness.
Use empty arrays to skip an earlier optional field, and omit trailing
empty arrays. The following table gives the four flags in order.

| Position | Codes |
| --- | --- |
| Profile | `b` body, `c` calls, `i` induction, `t` templates |
| Before proof | `p` proved, `r` refuted, `i` incomplete |
| After proof | Same as before |
| Contracts | `c` compatible, `b` breaking, `i` inconclusive, `u` unchecked |

The decoder counts changed obligations by kind and restores the ordinary
digest spelling. Packing requires exact reconstruction of every byte,
including the final LF. Unknown fields, contradictory counts, duplicate
keys, malformed frames and excess bytes cause exit 2 without a report.
Each direction supports `--max-bytes` for the output and caps the input
and output at 4 MiB. Only an ordinary fresh `--verify` with the full
receipt can establish a match to the selected source and tools.
