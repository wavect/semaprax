# Paired behavioral witness

This opt-in narrow workflow compares an explicit checked baseline and an
explicit candidate against the same inputs. It first regenerates the mutation
matrix and requires the candidate to have survived the caller's zero-argument
assertion roots. Only one by-value i64 parameter, i64 result and pure persistent
scalar call trees are admitted. A returned baseline value is an observation requiring independent review.

```sh
python3 -I -B scripts/graph_review/paired/witness.py \
  --compiler "$SPX" --scratch "$SSD_TMP" --baseline "$BASELINE" \
  --candidate "$MUTANT" --roots "$ROOTS" --target demo.choose \
  --proposal > "$SSD_TMP/paired-witness.json"
python3 -I -B scripts/graph_review/paired/witness.py \
  --compiler "$SPX" --scratch "$SSD_TMP" --baseline "$BASELINE" \
  --candidate "$MUTANT" --roots "$ROOTS" --target demo.choose \
  --proposal --verify "$SSD_TMP/paired-witness.json"
SPX="$SPX" python3 -I -B -m unittest discover -s scripts/graph_review/paired -p test_witness.py
```

The fixed lattice is `0, 3, -3, 2, -2, 1, -1`. One greedy pass attempts
power-of-two reductions toward zero, up to 64 paired probes. A divergence needs
both interpreters to return distinct valid i64 results. Preconditions, runtime
failures and capacity outcomes are inconclusive, never divergences. Receipts
bind exact inputs, compiler/tools, original mutation matrix, every observed
outcome and interpreter envelope, and distinguish no observed difference from
an inconclusive run. This is finite sampling with no equivalence guarantee.

`--proposal` appends a fresh `paired.generated` assertion to temporary copies,
using the observed baseline result. It checks old declarations stayed unchanged,
compiles and format-checks both copies, and interprets the proposed root on
both. It requires baseline return and candidate postcondition failure. Reachable
callee postconditions are refused so that failure provenance is not conflated.
The receipt returns the exact baseline proposal source for review and hashes the
candidate counterpart. It writes no input or repository file and grants no
approval or authority. The compiler and filesystem are trusted. Checks detect
persistent drift but cannot prevent transient races. `--verify` recomputes all
observations from live arguments and compares the full receipt. Exit 0 means a
real distinction was found (and a valid proposal if requested), 4 means none or
inconclusive, 1 means refusal and 2 means invalid CLI syntax.
