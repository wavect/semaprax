# Linked review matrices

For a wide signature, multiple labels or paired revisions, the
[label reviewer](LINKED-LABELS.md) checks all sink leaves in one traversal
without expanding the selector lists into a repeated policy packet.

This opt-in local tool derives one v2 linked question for every leaf of a
return value or a named function argument. Every question contains every root
input leaf as a separate source. This inventory does not infer which values
are sensitive. The linked review model and its limitations apply.

Use the trusted adapter and absolute paths described in
[linked review](LINKED-REVIEW.md). A policy can look like this.

```json
{"schema":"semaprax.linked-matrix-policy.v1","root":"ifc.root_pair_visible","sink":{"kind":"return"},"require_visit":false,"max_sources":16,"max_questions":64}
```

For an argument boundary use `{"kind":"argument","function":"ifc.gate","index":0}`.
The visit and limit fields are optional. Limits can be lowered but cannot
exceed 16 sources or 64 questions. Leaves are ordered by input index, then
field and case IDs. Variant tags precede payloads. Nested paths have at most
eight aggregate levels. Cycles, missing types, excess limits and missing
required visits refuse the entire review. An empty record has no leaf to
review and also refuses. The expanded packet must fit the linked 16 KiB
policy limit and shared work budget. Nothing is truncated.

```sh
python -I -B scripts/graph_review/linked_matrix.py \
  --adapter "$SPX_LINKED_HIR" --source "$SOURCE" --scratch "$SCRATCH" \
  --policy "$POLICY" > "$SCRATCH/matrix.json"
python -I -B scripts/graph_review/linked_matrix.py \
  --adapter "$SPX_LINKED_HIR" --source "$SOURCE" --scratch "$SCRATCH" \
  --policy "$POLICY" --verify "$SCRATCH/matrix.json"
```

Add `--compact` on both invocations for a compact receipt. It stores the
ordered source list once. Each row is `[sink, visits, counts]`. Each nonzero
count is `[source_position, mode, affected_visits]`, with a zero-based source
position and mode `data` or `control`. A missing count means zero. A row
with empty counts and positive visits reached the boundary without finding
a dependency. Zero visits means the boundary was absent. A nonempty count
list denies that row and therefore the whole matrix.

The full digest covers the original policy digest, matrix tool, checked
input, derived selectors and all witnesses. Keep the full receipt to inspect
paths. `--max-bytes N` refuses output that cannot fit. Replay compares the
entire freshly generated representation and requires the same compact option.
Exit 0 means no violation, 1 means denial and 2 means refusal. A receipt grants
no authority and is only valid for the checked input and local tool identities.
