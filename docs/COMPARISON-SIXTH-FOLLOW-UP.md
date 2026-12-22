# Cross-project follow-up VI

Status: Follow-up study of selected workloads.

Audience: Compiler contributors and benchmark maintainers.

This batch revisits the [AILANG structured review](AILANG-TWENTY-FOURTH-REVIEW.md),
[linked selections](COMPARISON-FIFTH-FOLLOW-UP.md), [AiLangCore numbers](AILANGCORE-NUMERIC-REVIEW.md)
and [editor feedback](THERA-FEEDBACK-REVIEW.md). The checks below ran locally
on Apple Silicon. They measure behavior within specific profiles. There was
no new head-to-head speed or token benchmark.

## Direct Copy record results · #2541, #2687 and #2688

The [unchanged input](../benchmarks/cross-language-v1/ailang/ifc/direct.spx.in)
previously produced two `SPX-T258` errors. It now checks directly and keeps a
single match in the graph.

```text
match input {
    Input::Item { v } if enabled => Pair { value: v, ok: true },
    _ => Pair { value: 7, ok: false },
}
```

[The rule](RFC-0002-ALGEBRAIC-DATA.md) requires a by-value Copy variant
scrutinee and an explicitly identified monomorphic Copy record with one
to eight direct scalar fields. It uses existing syntax, graph nodes, HIR
type and ownership joins and aggregate destinations. The selected arm
constructs the result once. Scalar scrutinees, owning inputs, nested
results and nine-field records retain their refusals in the focused cases.
There is no change to project boundary or export admission. Scalar
scrutinees were [admitted later](REFUTABLE-MATCH-V1.md#semantics) (#2855).

The [optional converter](../scripts/graph_review/transpose_record.rs)
now requires checked input and still validates its separate output.
The original and the [field-by-field projection](../benchmarks/cross-language-v1/ailang/ifc/direct.spx)
produced the same linked policy decisions and outputs. No source was
rewritten during verification.

- The [linked tests](../scripts/graph_review/test_direct_match.py) check
  exact source and sink identities. Equal variant constructors leave the
  output tag independent of the choice. Different constructors transfer
  both the input tag and guard as controls. In a nested match the failed
  outer guard and the inner payload comparison both control selection.
  A fallback value contributes data only to the value field. A secret in
  an unreachable arm contributes no route.
- The standalone interpreter, native executable and Node running the web
  build each passed 128 checks for each representation. Eight signed inputs
  crossed both Boolean choices. Each row checked one correct result, two
  deliberate mismatches and a guard fallthrough or unreachable-arm witness.
  Separate probes covered all eight field types and lazy selection with
  division by zero in an unchosen arm.
- Six focused Rust harness tests passed, including forged HIR and cleanup
  edges. Seven direct-match Python tests and three existing nested review
  tests passed. The compiler and Rust adapters were rebuilt for this change.

Use the private CLI, dependency paths and two helper build commands in the
[previous study](COMPARISON-FIFTH-FOLLOW-UP.md#direct-copy-variants-and-record-projections--26782680).
With those environment variables exported, the new Rust regression and the
live comparisons can be run separately.

```sh
cargo test --locked -j1 -p semaprax --test language -- --exact refutable_match::copy_variant_match_joins_flat_record_results
(cd scripts/graph_review && python3 -B -m unittest test_direct_match -v)
```

## From checked graphs to linked words · #2681 and #2682

The earlier Lean replay required a hand-written result formula for each
source digest. The [new replay](../proofs/darwin-select/GRAPH-PROOF.md) reads
the graph for each fresh build and checks a theorem relating the returned
X0 to an [independent Lean evaluator](../proofs/darwin-select/GraphExpr.lean).
The grammar includes two by-value `i64` parameters, nonnegative literals,
comparisons and conditional selections within a 32-node expression limit.
The wrapper must also fit the existing straight-line instruction decoder.

The [receipt](../proofs/darwin-select/graph-proof.json) covers five wrappers
including a new threshold choice on the second argument. For each wrapper,
Lean checked the equality for all input pairs, the Z3 mismatch query returned
`unsat` and 64 native executions agreed with the graph. The proof checked
a concrete distinguishing input for each inverted graph predicate. A
second fresh build reproduced the same receipt. The replay rejects malformed
identities, unsupported predicates, invalid machine words and excess inputs.

This is per-artifact translation validation. The checked graph's relationship
to the source, graph translation, instruction model, extraction, ABI, runtime
and native proof evaluation remain trust assumptions. General correctness
across the production compiler remains open in [#2528](https://github.com/wavect/semaprax/issues/2528).

## Signed input · #2683 and #2684

The [signed decimal Project](../examples/signed-decimal-project/README.md)
now parses bases 2–36. It accumulates negative magnitudes so the minimum
signed integer is representable throughout. Syntax errors outrank earlier
range errors. An invalid base takes precedence over both.

With `SPX` and `TMPDIR` set, `node examples/signed-decimal-project/verify.mjs`
checked 164 radix cases and 48 decimal cases on interpreter, native and
Wasm. The additional Wasm checks include all 256 second bytes in all 35
bases, both signed bounds and their neighbors. The combined 65,536-byte
binding limit allows 65,532 bytes of text alongside a four-byte radix.
One extra byte triggers adapter code 11.

## Diagnostic help · #2685 and #2686

The [Intent comparison](INTENT-EDITOR-REVIEW.md) exposed the difference
between help recorded by the compiler and advice visible during editing.
Enable [diagnostic help on hover](../scripts/editor_lsp/README.md#diagnostic-help-on-hover)
with `initializationOptions.semapraxDiagnosticHelpHover`. A standalone
buffer with no semantic hover can display help from its current validated
publication. The editor checks source bytes, URI, version and position
encoding. There is no second compiler request and no suggested edit.

With the same `SPX` and `TMPDIR`, run
`python3 -B -m unittest discover -s scripts/editor_lsp -p test_diagnostic_hover.py -v`.
Four focused tests passed along with nine existing hover-format and session
tests. These cover live UTF-8 and UTF-16 sessions, changes and reopening
the same URI, overlapping ranges, stale data and Markdown fencing.
