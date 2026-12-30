# What happens when a record field overflows?

The [SEMAPRAX](square.spx) and [AILANG](square.ail) functions return the
square of a signed count. They guarantee a nonnegative result. The first
function accepts counts from −100 through 100. The second has no bound.

## Local results

All three checks proved the bounded function. Here is how they treated
the unrestricted function on macOS arm64.

| Check | Result | Exit |
| --- | --- | ---: |
| AILANG 1.10.0 with Z3 4.12.5, default integers and strict mode | Verified with an integer overflow caveat | 0 |
| Same release with `--int-model=int64` | Overflow counterexample at −9223372036854775807 | 1 |
| SEMAPRAX record checker with z3-solver 5.5.0.0 | Overflow at 3037000500, confirmed by the interpreter | 3 |

AILANG reported that runtime equivalence was unestablished. Its default
verdict concerns the mathematical product. The SEMAPRAX checker asks
whether each executed operation fits a signed 64-bit value before using
the result in a postcondition. It compares the failing operation's status
and the sequence of contract events against the reference interpreter.
Solver witnesses need not be minimal or identical between implementations.

We also ran the two inputs around the positive boundary on both runtimes.
Both returned 9223372030926249001 for 3037000499. At 3037000500, AILANG
with runtime checks reported a failed postcondition. SEMAPRAX reported
multiplication overflow (`semaprax.arithmetic.v1`, code 3) in the body
before the postcondition. This is a difference in failure reporting.
No timing or generated-code equivalence is inferred.

## Reproduce

From the repository root, use the [record proof setup](../../../scripts/graph_review/VERIFY-CONTRACTS.md#prove-contracts-over-record-fields).
Run each command separately because the second and third checks exit nonzero.

```sh
DIR=benchmarks/cross-language-v1/ailang
ailang verify --json --strict "$DIR/square.ail"
ailang verify --json --strict --int-model=int64 "$DIR/square.ail"
"$PYTHON" -IB scripts/graph_review/verify_contracts.py --record-contracts --source "$DIR/square.spx" --compiler "$SPX" --scratch "$TMPDIR"
```

For direct execution, in a scratch copy append
`export func main() -> int ! {} { unconstrained({count: 3037000500}) }`
to `square.ail` and replace the zero in the body of `main` in
`square.spx` with `unconstrained(Input { count: 3037000500 })`.
Repeat with 3037000499. From that directory run the following separately.

```sh
ailang run --verify-contracts --entry main square.ail
"$SPX" interpret square.spx --function app.main
```
