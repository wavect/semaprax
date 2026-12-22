# Fresh checked graph to Lean return proof

This opt-in replay builds a fresh source and its private linked wrapper using
`replay.py`. It independently reifies the exact checked graph into a bounded
Lean expression tree and generates a theorem relating that tree's value to
the decoded, actual linked word list for **all pairs of i64 inputs**. It does
not use the four fixture-specific formulas in `sequence_replay.py`. The
existing fresh Z3 graph-to-machine validation and native boundary checks also
run. Earlier receipts are neither edited nor reused as fresh evidence.

The supported graph fragment has precisely two distinct value i64 parameters,
no effects, calls, contracts or statements, and at most 32 expression nodes.
It accepts parameter references, canonical nonnegative i64 literals, and `if`
with signed i64 comparison conditions. Other graph versions, types, operations,
projections, duplicate expression or parameter identities, and duplicate JSON
keys refuse. A root conditional with an effective inverted-predicate mutation
is required by this replay's negative control. The underlying word decoder
still admits only the limited straight-line instruction set described in
[SEQUENCE.md](SEQUENCE.md). Unknown words or inconclusive solvers refuse.

For each artifact the replay derives a concrete witness that distinguishes
its original graph tree from one with the root condition inverted. Lean checks
that witness on its independent evaluator. It also checks that its own decoder
accepts exactly the word descriptors passed to the return theorem. Separately,
the fresh validation mutates machine conditions, tests malformed words and
checks native boundary outputs. Refusal controls reject unsupported predicates
and aliased parameter identities. A model or tool drift invalidates the run.

Use a private compiler helper, Lean 4.34, Python with Z3, Clang and an existing
scratch directory, all at absolute paths. The helper is built as in [README.md](README.md).

```sh
"$PY" -I -B proofs/darwin-select/test_graph_reify.py
"$PY" -I -B proofs/darwin-select/graph_proof_replay.py \
  --helper "$SCRATCH/select-emit" --clang "$CLANG" --lean "$LEAN" \
  --scratch "$SCRATCH" > "$SCRATCH/select-graph.json"
```

The default [threshold example](fixture-graph-parametric.spx) falls outside
the four SHA-keyed historical formulas. Repeat `--source /absolute/file.spx` for
other canonical inputs in the profile. `--verify /absolute/receipt.json`
rebuilds and demands byte-identical evidence. Timeout or an unsupported shape
stops the replay. Reports bind source, graph, generated C, image and
word hashes, the reified tree, generated Lean proof, inputs, tools, per-theorem
axiom inventories and the mutation witness.

The [five-case local receipt](graph-proof.json) includes the threshold
example first, followed by minimum, maximum, constant selection and the
two-threshold bucket. To exercise that ordered set in a private scratch
directory, use the same tools as above and run from the repository root.

```sh
dir="$PWD/proofs/darwin-select"
graph_proof() {
  "$PY" -I -B "$dir/graph_proof_replay.py" \
    --helper "$SCRATCH/select-emit" --clang "$CLANG" --lean "$LEAN" \
    --scratch "$SCRATCH" --source "$dir/fixture-graph-parametric.spx" \
    --source "$dir/fixtures/min.spx" --source "$dir/fixtures/max.spx" \
    --source "$dir/fixtures/choose.spx" --source "$dir/fixtures/bucket.spx" "$@"
}
graph_proof > "$SCRATCH/graphs.json"
graph_proof --verify "$SCRATCH/graphs.json"
```

Lean's `bv_decide` uses native evaluation. Its explicitly reported native axioms
are trusted. The proof additionally trusts the compiler's checked graph as a
faithful source projection, the closed graph-to-Lean bridge, extraction and
word binding, the handwritten ISA semantics, ABI, loader and Z3. It does not
establish soundness of the entire source language, general generated C,
physical hardware, arbitrary wrappers or other targets.
