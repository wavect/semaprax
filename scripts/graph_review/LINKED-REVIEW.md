# Review a scalar boundary across imports and callbacks

For individual fields, tags and payloads, use the
[structured v2 policy](STRUCTURED-REVIEW.md). Both versions use this adapter.

Use this opt-in local check to ask whether a root parameter can influence
a returned value, the argument to a named function, or entry into that
function. A helper can discard its argument and still be a sensitive sink.
Select the argument boundary to check that case.

## Run one question

Use a trusted local SEMAPRAX library, its matching Cargo dependency directory
and a matching serde_json rlib. Set `RLIB`, `DEPS`, `SERDE_JSON`, `SCRATCH`
and `PYTHON` to absolute paths. Use a private scratch directory on the SSD.
The adapter embeds the compiler. Rebuild it when the library changes.

```sh
D=scripts/graph_review
C="$PWD/benchmarks/cross-language-v1/ailang/ifc/linked-cases"
export SPX_LINKED_HIR="$SCRATCH/linked_hir" SEMAPRAX_AUDIT_SCRATCH="$SCRATCH"
rustc --edition=2021 -C debuginfo=0 -L "dependency=$DEPS" \
  --extern "semaprax=$RLIB" --extern "serde_json=$SERDE_JSON" \
  "$D/linked_hir.rs" -o "$SPX_LINKED_HIR"
"$PYTHON" -I -B -m unittest discover -s "$D" -p test_linked_review.py

cat > "$SCRATCH/policy.json" <<'JSON'
{"schema":"semaprax.linked-policy.v1","root":"ifc.linked.root_transitive","sources":[0],"sink":{"function":"ifc.linked.gate","index":0}}
JSON
set -- --adapter "$SPX_LINKED_HIR" --scratch "$SCRATCH" \
  --source "$C/project/semaprax.toml" --policy "$SCRATCH/policy.json"
"$PYTHON" -I -B "$D/linked_review.py" "$@" > "$SCRATCH/report.json"
"$PYTHON" -I -B "$D/linked_review.py" "$@" --verify "$SCRATCH/report.json" --max-bytes 512
```

Both review commands above intentionally exit 1. The transitive call passes
slot zero to the gate, although the gate always returns 7. Change the sink
to `"return"` and run a fresh review without the old receipt. That question
exits 0. For a callback example use `callbacks.spx`, root
`ifc.callbacks.root_selected` and sink `ifc.callbacks.publish` at index 0.

- **Exit 0** means no modeled violation. Check `boundaries` to distinguish a
  zero-visit target from a visited target with no dependency.
- **Exit 1** means at least one dependency. The report remains available,
  including on successful replay of a denial.
- **Exit 2** means a refused review. Invalid or stale input, unmodeled work
  or a budget too small for every decision yields no receipt.

Use explicit stable function IDs. Source slots are a sorted unique list
of 1–16 zero-based scalar parameter indices. The caller supplies the labels
and chooses one sink per question. There is no inference of which inputs
are private or which outputs need protection.

## Batch and replay

To share the checked input across up to 64 questions, put complete policy
objects in the ordered `policies` array of a `semaprax.linked-batch-policy.v1`
object. The entire policy file must fit in 16 KiB. Each question starts
with fresh bindings. Any invalid question refuses the entire packet.
A denial in any row denies the packet. Order, repetitions and exact policy
bytes participate in replay.

Full reports include the policy, checked projection and input digests,
tool identities, direct and indirect calls and one witness per affected
slot and mode per boundary visit. In a call row, `parent` indexes the
enclosing application. An expression ID may recur on both argument entry
and result return. The path is a dependency witness, not an execution log.
For Projects the source digest covers the manifest, while the projection
includes the authenticated graph with provider digests and Project revision.
Two fresh Project projections must agree. Single files are checked from
an immutable private copy. Callers must trust the adapter and local tools
and keep inputs stable during the review. This is a drift check, with no
atomicity guarantee against concurrent editors.

`--verify` compares the complete freshly encoded report with an opaque
prior full receipt. `--max-bytes` requests a brief, including its final LF.
The URL-safe Base64 `sha256` binds the full report. Keep the matching
question and receipt to interpret a brief. Batch rows contain
`[decision, boundary_count, counts]` in request order. Each count is
`[source_index, mode, affected_visits]`. A brief never substitutes for
the full receipt during replay.

## Scope and refusal

[The adapter](linked_hir.rs) validates checked single-file HIR or the
authenticated Project entry closure. [The analysis](linked_flow.py)
substitutes actual arguments at each application, tracks function values
through aliases and helper returns and joins possible branch targets.
A selector controls a conditional result and branch-local calls. A lazy
left operand controls evaluation of the right side. Choice of callable
controls entry into that target. Evaluating its arguments precedes entry.
Both alternatives are reviewed even for a constant condition. Equal arms,
correlated choices and infeasible branches can therefore give conservative
findings.

The admitted slice is acyclic, pure, contract-free, explicitly identified
functions with immutable lets, scalar literals, places, unary and binary
operations, branches, direct calls and noncapturing scalar function values.
Supported scalar types are i64, i32, u8, usize, bool and char. Root inputs
and results must be scalar. Project imports and private callback values
follow the respective compiler profiles. This route does not model contracts,
termination, timing, traps, heap state, closures, effects or filesystem
operations. Use [filesystem egress review](FS-EGRESS.md) separately.

The adapter limits projection to 4,096 eligible functions and a shared
50,000-expression budget. It marks excessive depth and unsupported
expressions for refusal on traversal. The reviewer limits projections
to 16 MiB, full reports to 4 MiB, evaluated expression depth to below 96,
visits to 20,000, calls to 1,024, possible targets per value to 64 and
witness work to 100,000 units. Batches additionally cap combined visits
and witness work at 100,000. The check grants no authority, executes no
subject code and cannot establish machine-code correctness.
