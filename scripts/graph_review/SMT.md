# Bounded multi-variable contract comparison with local Z3

This opt-in experiment compares checked contracts of one persistent, pure i64
function across two single-module sources. It requires a caller-selected,
absolute trusted `z3` executable and an explicit finite inclusive i64 box.
The bounds apply to **every argument and result**, so a compatible verdict is
only about that box. Each side is freshly compiled to a checked graph; function
parameters are aligned by position. Up to four i64 parameters are admitted.

```sh
export SPX="$CARGO_TARGET_DIR/debug/semaprax"
export SPX_SOLVER=/absolute/path/to/z3
export BEFORE="$PWD/scripts/graph_review/smt_old.spx"
export AFTER="$PWD/scripts/graph_review/smt_new.spx"
python3 -I -B scripts/graph_review/smt_compare.py --compiler "$SPX" --solver "$SPX_SOLVER" \
  --before "$BEFORE" --after "$AFTER" --target rates.rate --scratch "$SSD_TMP" --min -3 --max 3 \
  > "$SSD_TMP/smt-receipt.json"
python3 -I -B scripts/graph_review/smt_compare.py --compiler "$SPX" --solver "$SPX_SOLVER" \
  --before "$BEFORE" --after "$AFTER" --target rates.rate --scratch "$SSD_TMP" --min -3 --max 3 \
  --verify "$SSD_TMP/smt-receipt.json"
SPX="$SPX" SPX_SOLVER="$SPX_SOLVER" python3 -I -B -m unittest discover -s scripts/graph_review -p test_smt_compare.py
```

Clauses may contain unprojected positional i64 variables, literals, checked
`+`, `-`, `*`, unary minus, comparisons, Boolean connectors and signed `%` by
a positive literal. Both branches are admitted before evaluation. SMT uses
mathematical integers with explicit signed i64 overflow guards and implements
truncating signed remainder, not Z3's negative-operand Euclidean remainder.
Short-circuit definedness matches the checked expression's evaluation order.
Variable divisors, division, unsupported types, calls, projections and other
shapes refuse; overflow anywhere in the admitted box is inconclusive. The box
is limited to ±1,000,000 and width at most 10,000. Z3 has a 5-second query
budget, 256 MiB limit, bounded output and an outer timeout.

The checked example narrows `x + y < 3` to `x + y < 2`; it should exit 3
with an input satisfying `x + y == 2`, then reproduce the old return and new
precondition refusal in the checked interpreter.

The queries check nonempty old/new/shared domains and nonempty bounded result
sets, then search for a removed input or a newly permitted result. Unknown,
empty or unsafe cases are inconclusive; unsupported shapes and solver failures
refuse. Every SAT counterexample is re-evaluated by a separate Python evaluator
of the checked graph; empty-result witnesses are replayed with fixed arguments.
Removed-input witnesses additionally require actual old/new interpreter
responses (old returns, new rejects a precondition). An added-result witness is
only a logical permitted result; it is not claimed to be an observed return.
The solver and its UNSAT answers are trusted; this tool emits no proof
certificate, and it does not prove arbitrary precision source arithmetic,
whole-program compatibility, backend correctness or execution on other targets.

`semaprax.smt-contract-comparison.v1` binds exact sources, checked graphs,
compiler, solver, helper identities, bounds, queries, outcomes and witness
replay. `--verify` compares an exact full receipt against fresh execution; it
never executes commands or selects a solver from receipt data. Exit 0 means no
violation found in the complete admitted box; 3 means a replayed violation;
4 means inconclusive; 1 means refusal; 2 means invalid CLI syntax. The report
carries no authority to alter source or skip verification.

The [local replay](smt-local.json) found `x = 2, y = 0` in the box
`[-3, 3]`. The old module returned 0 and the new module refused the
input at its precondition. All eight queries completed, and verification
regenerated the same receipt. Both invocations exit 3 for this regression.

Each compound remainder binds its dividend once in an SMT-LIB `let`. The
binding prevents repeated expansion of a deeply nested dividend. The adapter
refuses requests above 1 MiB before invoking Z3. The controls include 100
nested remainders and an interpreter replay of `x % 5 % 3` for negative `x`.
