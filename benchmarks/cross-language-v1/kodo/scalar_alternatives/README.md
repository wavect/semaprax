# Scalar boundaries and a square-root alternative

The alternative `v010.spx` retains the original signature, stable identity,
precondition, floor postcondition and entrypoint. For positive `n`, its
initial value is `n / 2 + 1`. While that estimate exceeds `n / estimate`, one
Newton step strictly lowers it. Write `r = floor(sqrt(n))` and `v` for the estimate.
Initially `v >= r`. When the loop runs, `v > r`. Since
`n >= r² >= v(2r - v)`, the integer quotient is at least `2r - v`.
Averaging and rounding down therefore never takes the estimate below `r`.
The strict decrease ends at `r`. For `n > 0` the divisor stays positive.
While the guard is true, the sum is at most `2v - 1` and hence at most
`2 floor(n / 2) + 1 <= i64::MAX`. Zero returns before division.
This is source reasoning. The runs below exercise a bounded set of inputs.

The original performs ten unconditional steps before checking convergence.
The alternative checks immediately, so it avoids unnecessary steps on small
inputs. `boundaries.py` records independent integer traces and verifies each
result with Python's `math.isqrt`. It also reports complete source byte and
token counts under the two pinned offline vocabularies. Those counts and
iteration counts are measurements for the listed inputs, not wall-clock
performance claims.

For success and refusal probes, the runner compiles fresh programs and checks
interpreter, native and Core Wasm output separately. It checks all existing
SEMAPRAX refusal vectors, adjacent safe arithmetic values and both square-root
sources at zero, small numbers, square boundaries and i64::MAX. Native errors
must be contract failures from the selected stable function. Interpreter errors
must match the exact precondition status and Wasm must invoke the documented
contract-failure selector. It reports source, compiler, Node, runner and
artifact hashes. Upstream undefined overflow cases are never executed.

Use a trusted compiler and Node, local cached tokenizers, and an existing
private SSD scratch directory. The script runs cases serially. It invokes no
full gate. Outputs and build products stay under that scratch directory.

```sh
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/kodo/scalar_alternatives -p 'test_boundaries.py'
python3 -I -B benchmarks/cross-language-v1/kodo/scalar_alternatives/boundaries.py --compiler "$SPX" --node "$(command -v node)" --scratch "$SSD_SCRATCH" > "$SSD_SCRATCH/local-boundaries.json"
```

This is local bounded evidence, not a hosted qualification or a claim about
unobserved toolchains.

[Boundary results](local-boundaries.json) include 46 successful runs and 16
precondition refusals on each backend. Both square-root variants return
the same floor on all 18 inputs. The modeled iteration sum falls from 274
to 187, and the complete source falls from 183 to 147 tokens on both
vocabularies.

## Rebuild and reconcile all twenty tasks

Use the [native replay dependencies](../NATIVE.md), trusted binaries,
the pinned Kōdo Git objects, cached tiktoken 0.12.0 vocabularies and
absolute paths. The original measurements remain in their own directories.
Run the following separately in Bash from the repository root in an isolated
environment suitable for executing both toolchains and generated programs.

```bash
base=benchmarks/cross-language-v1/kodo
sc="$base/scalar_alternatives"
col="$base/collection_alternatives"
pair=(--compiler "$SPX" --kodo "$KODO" --kodoc "$KODOC" --runtime "$RUNTIME" --z3-library "$Z3_LIBRARY")
python3 -I -B "$col/compare.py" --compiler "$SPX" --kodo "$KODO" --scratch "$SSD_TMP" > "$SSD_TMP/alt.json"
python3 -I -B "$col/rematch.py" "${pair[@]}" --scratch "$SSD_TMP" --comparison "$SSD_TMP/alt.json" > "$SSD_TMP/collections.json"
python3 -I -B "$sc/matched.py" "${pair[@]}" --scratch "$SSD_TMP" > "$SSD_TMP/scalars.json"
python3 -I -B "$sc/report.py" "${pair[@]}" --scalar "$SSD_TMP/scalars.json" --collection "$SSD_TMP/collections.json" --comparison "$SSD_TMP/alt.json"
python3 -I -B -m unittest discover -s "$sc" -p 'test_*.py'
```

The [scalar](local-matched.json) and [collection](local-collections.json)
runs each build forty pairs. The latter binds all 66 separate [element and
length observations](local-alternatives.json). Fixed inputs include signed
division and a large square, and bound recursive Fibonacci to ten. Arithmetic
outside the shared domains is tested separately on SEMAPRAX. Only the
generated entrypoints change between inputs for each fixture.

The [combined report](local-report.json) recomputes source costs, expected
values and program output hashes from local fixtures and pinned Git blobs.
It checks both tokenizers, tool identities and exact input order. It models
the pinned ten-step square root independently and checks any different binary
search index against the actual array and target. It validates recorded
binary digest syntax but does not authenticate historical executions.
Rerun the builds for fresh execution evidence. See the
[seventh review](../../../../docs/KODO-SEVENTH-REVIEW.md) for all rows.
