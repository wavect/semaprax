# Explicit filesystem flow review

These tools inspect a fresh checked graph; they never execute the source or
publish a filesystem operation. The caller labels selected filesystem read and
write expression IDs in a revision-bound inventory. A read is not automatically
classified as secret. Selected writes may have `data` witnesses to a `path`,
`path_length`, `payload`, or `payload_length` argument. `control_site` means a
write is nested under a source-dependent `if` branch or lazy boolean right operand; `control_value` means an
argument depends on source-influenced selection or host-operation results.
Witnesses carry expression and binding-related IDs, not runtime bytes. They are
static potential dependencies, can include dead branches and do not prove an
operation executes. Absence of a witness is not a noninterference, safety,
confidentiality or authorization proof. Conditional status/failure and timing
channels, runtime state and host behavior are not modeled.

The profile starts at one persistent function in an exact Filesystem v1
graph (v41). It admits immutable `let` bindings, blocks, literals, unprojected
places and byte views, equality and ordered comparisons, lazy `&&` and `||`,
direct `core.bytes.len` calls, reads, writes and structured `if` expressions.

Direct local helpers may pass and return `bool`, `i64`, `usize` or `u8` by
value. Each call checks its arguments and binds a fresh parameter environment.
Dependencies follow actual uses through transitive calls. A helper returning
a constant can ignore a read-derived argument. The analysis still inspects
that argument for writes. Helper bodies share the root's work and depth
budgets. They must be unambiguous, nonrecursive and contract-free. Helpers
may read and write. Their parameters and return must use the admitted
scalar value types. A helper with `fs.read` must have a read in its own
expanded body. A read in a caller-supplied argument does not count towards
that declaration. Argument dependencies and caller control flow propagate
into helper writes. When either endpoint is inside a helper, `source_calls`
and `sink_calls` list call expression IDs from the root to each endpoint.
An empty list denotes the root. Repeated invocations share a site ID
but retain separate call paths. The analyzer
compares each function’s direct calls and filesystem facts to the traversed
expressions and refuses unsupported expressions, loops, mutation and projected
places. The inventory includes the selected root and its transitive call slice.

Host expression IDs and direct calls must match
compiler-emitted filesystem facts and call inventory. Compiler, graph revision,
source bytes and exact selection bytes are bound and freshly checked; the
compiler and stable filesystem are trusted and edit-and-restore races remain.
For lazy operands, `rhs_true` denotes the right operand of `&&`, and
`rhs_false` denotes the right operand of `||`. Size, depth, work and output
bounds refuse instead of truncating. The analysis permits 20,000 visited
expressions, depth 128, 4,096 findings and 250,000 accumulated path units.
Each returned dependency costs one unit plus the lengths of its witness
and source invocation path. These bounds cover static review work.

Use [egress review](FS-EGRESS.md) for a complete inventory with explicit
exceptions, per-route counts and independent policy comparisons.

Obtain a starting selection from the same compiler and source. It enumerates all
read and write sites in the selected function and its transitive call slice; it is an inventory, not a
security classification. Edit `sources` and `sinks` to choose sites and assign
meaningful labels, retaining the exact source digest, revision and function.
At least one source is required. Set a sink value to `null` to explicitly mark
it absent in a paired snapshot. Unselected write sites are counted in reports.
Selection inventories the declared call slice. Analysis independently checks
that all expressions and direct calls match that inventory before a decision.

```sh
python3 -I -B scripts/graph_review/fs_flow_select.py --compiler "$SPX" --source "$SOURCE" --function filesystem.run --scratch "$SSD_TMP" > "$SSD_TMP/selection.json"
python3 -I -B scripts/graph_review/fs_flow.py --compiler "$SPX" --source "$SOURCE" --selection "$SSD_TMP/selection.json" --scratch "$SSD_TMP" > "$SSD_TMP/flow.json"
python3 -I -B scripts/graph_review/fs_flow.py --compiler "$SPX" --source "$SOURCE" --selection "$SSD_TMP/selection.json" --scratch "$SSD_TMP" --verify "$SSD_TMP/flow.json"
```

A paired report uses one selection for each exact snapshot. Use the same
function and caller-assigned source/sink labels on each side; generate fresh
selectors for each revision and deliberately map labels to the intended sites.
The generated ordinal labels are local conveniences, not persistent identities.
Added/removed rows compare source label, sink label, dependency kind, argument
role and branch side. Per-side reports retain expression witnesses and source
bindings. A changed witness alone with the same classification is not an added
flow; newly unselected sites are outside the comparison. The caller pairing is
an assertion, not an inference that two expressions are identical. A stale ID,
missing selected site, mismatched source/revision, or unsupported side refuses
rather than producing a partial before/after verdict.

```sh
python3 -I -B scripts/graph_review/fs_flow_select.py --compiler "$SPX" --source "$BEFORE" --function filesystem.run --scratch "$SSD_TMP" > "$SSD_TMP/before-selection.json"
python3 -I -B scripts/graph_review/fs_flow_select.py --compiler "$SPX" --source "$AFTER" --function filesystem.run --scratch "$SSD_TMP" > "$SSD_TMP/after-selection.json"
python3 -I -B scripts/graph_review/fs_flow_delta.py --compiler "$SPX" --before "$BEFORE" --after "$AFTER" --before-selection "$SSD_TMP/before-selection.json" --after-selection "$SSD_TMP/after-selection.json" --scratch "$SSD_TMP" > "$SSD_TMP/flow-delta.json"
python3 -I -B scripts/graph_review/fs_flow_delta.py --compiler "$SPX" --before "$BEFORE" --after "$AFTER" --before-selection "$SSD_TMP/before-selection.json" --after-selection "$SSD_TMP/after-selection.json" --scratch "$SSD_TMP" --verify "$SSD_TMP/flow-delta.json"
```

`--verify` recomputes from live arguments and compares the complete receipt
bytes. It does not execute receipt-supplied paths. Focused synthetic and optional
live compiler checks, with an SSD scratch directory:

```sh
TMPDIR="$SSD_TMP" SPX="$SPX" python3 -I -B -m unittest discover -s scripts/graph_review -p test_fs_flow.py
```

## Refuse a modeled flow in CI

Use `--deny-flow FUNCTION_ID` with the normal review command to compare
the selected stable function to a caller-supplied policy root. The tool
requires every read and write site in that function and its transitive call slice. It rejects missing,
duplicated, null and unknown site IDs, including omissions that could make
a finding disappear. A fresh compiler graph supplies the site sets. As
with inspection, at least one read is required.

```sh
python3 -I -B scripts/graph_review/fs_flow.py --compiler "$SPX" \
  --source "$SOURCE" --selection "$SSD_TMP/selection.json" \
  --scratch "$SSD_TMP" --deny-flow filesystem.run
```

| Exit | Result |
| --- | --- |
| 0 | `no_witness` in the admitted fragment |
| 1 | `deny` with at least one static witness |
| 2 | Refusal, including an unsupported graph or stale selection |

Only exit 0 satisfies this narrow policy. Policy replies wrap the complete
ordinary report in `semaprax.fs-flow-policy.v1`. A verified previous denial
still exits 1. No policy reply runs code, controls runtime filesystem
access or certifies confidentiality outside the inspected dependencies.
