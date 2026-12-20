# Generated proof trials

`proof_trials.py` samples pure scalar functions in the `prove_body.py` profile using the checked interpreter. It is an opt-in local review, not a proof, a quality gate, or authority to publish. A successful sample does not establish contract usefulness, correctness, backend parity, or agreement with intent.

Use a trusted absolute compiler, an existing private absolute scratch directory, and the same optional Z3 environment as [body proofs](BODY_PROOF.md):

```sh
python3 -I -B scripts/graph_review/proof_trials.py --compiler "$SPX" --source "$SOURCE" --scratch "$TMPDIR" > "$TMPDIR/trials.json"
python3 -I -B scripts/graph_review/proof_trials.py --compiler "$SPX" --source "$SOURCE" --scratch "$TMPDIR" --verify "$TMPDIR/trials.json" --compact --max-bytes 4096
```

Each supported function gets a solver witness and up to 16 distinct inputs, including satisfiable individual parameter boundary probes (i64 minimum, -1, 0, 1, maximum, or both Boolean values). All requirements must be safe and true on every generated input. These probes are not exhaustive combinations and solver-selected values can change between environments. The result labels unsatisfiable premises `empty`, unhandled profiles `unsupported`, and solver uncertainty `unknown`; none is a successful sample. Per trial the receipt records the interpreter outcome and the function's independently computed body-proof status. A failed runtime outcome is an observation, not necessarily a refutation of a particular obligation.

Exit 0 means every row generated inputs and all sampled calls returned; 3 means at least one sampled call failed; 4 means at least one row was empty, unsupported or unknown without an observed failure; 2 means refusal with no partial receipt. Exact replay recomputes the receipt; compact output is not replay input. Source, graph, compiler, solver and tool identities are bound and checked for drift. Trust the checked graph, solver, interpreter, tools and filesystem; hashes are not authentication or locks. See [BODY_PROOF.md](BODY_PROOF.md) for proof scope and limits.
