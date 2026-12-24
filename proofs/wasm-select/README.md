# Fresh scalar selection exports on Core Wasm

This opt-in experiment builds fresh scalar Wasm exports and relates their
checked graphs to their emitted instruction bodies. The five default cases are
the threshold example and the Darwin minimum, maximum, constant-selection and
bucket fixtures. Other canonical sources can be selected with repeatable
`--source /absolute/file.spx` arguments. The helper is built from the existing
Darwin selection emitter; the compiler's checked graph must match its graph and
the scalar manifest must bind the same graph revision and module bytes.
The default run also pins the [linked arm64 receipt](../darwin-select/graph-proof.json)
and requires equal sets of source, graph and reified AST digest triples.
Explicit source selections skip this fixed-corpus comparison.

For each selected source, the replay validates the complete binary's section
order, exact type and import signatures, function indices, mutable depth
global, only export, and absence of other sections. The export must reset the
depth and call the selected helper. The helper must have the exact supported
depth admission and restoration bytes. Its expression is decoded with a
bounded typed operand stack. The admitted expression operations are argument
locals, nonnegative single-byte i64 constants (0 through 63), signed i64
comparisons, and nested `if` expressions returning i64. Unknown instructions,
invalid stack shapes, noncanonical LEB encodings, changed wrappers, additional
sections and excessive input fail closed. Here Node validates the separate
unexported `main` body as part of the module. The stronger
[whole-module replay](MODULE.md) models that call in Lean and checks the
result with temporary exports.

Lean independently encodes the decoded expression tree and checks equality to
the actual helper expression bytes. It models the checked wrapper's depth
reset, one entry, unsigned limit check and restoration. For every pair of
64-bit inputs it then proves the modeled exported result equals the separate
checked graph AST evaluator. The byte-to-wrapper correspondence is a
hand-reviewed assumption. A flipped Wasm comparison must yield a solver witness;
Lean independently checks that witness. Node runs both the original and the
mutated export on it and must reproduce the two distinct predicted results.
Truncation, trailing data, changed export name and changed wrapper call target
are rejection controls. Node executes each actual export on 64 signed boundary
pairs, using imports that throw if called unexpectedly.

The selected functions compare and choose. They have no `i64` arithmetic, so a
plain build and a `--certify` build have the same bytes, and the replays use the
plain build.

Use a previously built compiler, the helper built from `proofs/darwin-select/emit.rs`,
Lean 4.34, Node, Python with Z3, and an existing private scratch directory on
the external SSD. All executable, source and scratch paths must be absolute.

```sh
"$PY" -I -B proofs/wasm-select/test_decoder.py
"$PY" -I -B proofs/wasm-select/replay.py \
  --compiler "$SPX" --helper "$SCRATCH/select-emit" --lean "$LEAN" \
  --node "$NODE" --scratch "$SCRATCH" > "$SCRATCH/wasm-select.json"
```

Pass `--verify /absolute/path/to/receipt.json` to rebuild and require an
identical receipt. Each result binds source, checked graph and revision,
manifest, full module, expression bytes, generated Lean document, CLI, helper,
Node, Lean and model digests. The replay captures the exact theorem axiom
inventory and rejects unrecognized axioms. Lean `bv_decide` native evaluation
axioms are trusted where reported. A different toolchain can generate a new
valid receipt but cannot silently reproduce an old digest.

The proof trusts source-to-graph projection, graph reification, module decoder
and Lean binding, the handwritten Wasm expression and wrapper semantics, Lean,
Z3, the scalar ABI and host. It does not formalize a Wasm engine or JIT, all
possible generated code, imports, resource cleanup, concurrent/reentrant calls,
or arbitrary source features. The fixed helper depth-failure branch is
unreachable from this reset wrapper under the model and is not proved in
isolation. Node observations test actual execution only for the recorded cases.
