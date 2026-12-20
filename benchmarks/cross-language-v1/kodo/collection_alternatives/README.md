# Standalone sort and merge alternatives

These are independent checked-in source alternatives. The original benchmark
fixtures and their receipts remain unchanged. `v019.spx` uses bubble sort.
Its descending upper bound removes a subtraction in the inner loop. `v020.spx`
uses one linear merge loop, with lazy `||` and `&&` guarding both index reads.
Both preserve the original entrypoint, persistent identities, signatures and
contracts. Merge reserves exactly the sum of input lengths. Neither fixture
requires a decoder or source transport scheme.

`v019-nested.spx.refused` records the attempted nested `vec_set` rewrite. It is
not a runnable candidate. The compiler rejected the ownership transfer inside
the loop. No conclusions about its performance follow from this control.

The comparison rebuilds each candidate length and element observation through
the interpreter and native compiler, including the original collection vectors
and additional empty, exhausted, duplicate, ascending and descending inputs.
It independently checks each historical native source/element hash and matched
single-observation token row against pinned upstream Git objects and the
retained receipts. The fresh compiler hash is reported separately from the
historical tool identity. It compares exact whole-file source and matched driver
bytes on both pinned tokenizers.

Run, one at a time, with absolute paths and an SSD scratch directory.

```sh
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/kodo/collection_alternatives -p 'test_*.py'
python3 -I -B benchmarks/cross-language-v1/kodo/collection_alternatives/compare.py --compiler /absolute/path/to/semaprax --kodo /absolute/path/to/kodo --scratch '/Volumes/Extreme SSD/path/to/scratch' > /absolute/path/to/receipt.json
```

This produces local evidence only. It reports exact source, execution and
vocabulary identities. It does not certify performance on other machines or
claim proof of behavior outside the bounded corpus.

## Paired native rerun

The [alternative receipt](local.json) covers 31 sort and 35 merge observations.
The [rematch](local-rematch.json) compares both languages on the same 40
single-observation inputs and also records full Kōdo sequence controls.
The latter cover eight inputs per collection algorithm. Every length and
element must match the independent oracle and the corresponding SEMAPRAX
interpreter and native observations in the alternative receipt.

Use the [native replay prerequisites](../NATIVE.md), offline tiktoken 0.12.0
vocabularies and a disposable checkout. Set all paths to absolute paths. Run
each command separately with a private scratch directory on the SSD. The
first command replaces the local evidence in that disposable checkout.
The second command requires the same compiler digest.

```sh
dir=benchmarks/cross-language-v1/kodo/collection_alternatives
python3 -I -B "$dir/compare.py" --compiler "$SPX" --kodo "$KODO" \
  --scratch "$SSD_TMP" > "$dir/local.json"
python3 -I -B "$dir/rematch.py" --scratch "$SSD_TMP" --compiler "$SPX" \
  --kodo "$KODO" --kodoc "$KODOC" --runtime "$KODO_RUNTIME" \
  --z3-library "$Z3_DYLIB" > "$SSD_TMP/local-rematch.json"
```

The cost comparison includes the complete driver for each input. For sort
and merge the requested observation is length. The additional full sequence
checks are independent correctness evidence, excluded from those token totals.
See the [review](../../../../docs/KODO-SIXTH-REVIEW.md) for per-task totals,
the duplicate-index exception and limits on generalization.
