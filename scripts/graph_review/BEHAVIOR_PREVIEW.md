# Compare actual scalar behavior

`behavior_preview.py` compares one explicitly selected persistent function in
independently checked before and after sources. It requires both function bodies
to prove in the bounded scalar body profile. Matching signatures admit up to
four `i64` or `bool` value arguments and an `i64` or `bool` result.

```sh
behavior() {
  "$PYTHON" -I -B scripts/graph_review/behavior_preview.py \
    --compiler "$SPX" --scratch "$SCRATCH" --root "$STABLE_ID" \
    --before "$BEFORE" --after "$AFTER" "$@"
}
behavior > "$SCRATCH/behavior.json"
behavior --verify "$SCRATCH/behavior.json" --compact --max-bytes 4096
```

Use absolute trusted tool and source paths and private scratch space. A full
receipt binds both independently generated body proofs, sources, graphs, tools,
solver and driver. `--verify` regenerates and compares the full receipt.
Compact output alone cannot establish a match. Both output forms have a 4 MiB
ceiling and respect the selected byte budget without truncation.

A satisfiable shared domain is checked separately before searching for unequal
results. `difference` (exit 3) includes the typed arguments, predicted results,
and independently interpreted observations from both sources. A mismatch
refuses the report. `no_difference_found` (exit 0) means the bounded symbolic
query found no unequal outputs on shared admitted inputs. It says nothing about
inputs admitted on only one side. `disjoint`, `unproved`, `unsupported` and
`unknown` exit 4. Invalid input, drift, replay disagreement or stale evidence
refuses without output (exit 2). The solver uses the body proof limits. Resource
limits and model choice can affect replay.

This local check cannot determine intent or whole-program equivalence.
It grants no execution or publication authority.
