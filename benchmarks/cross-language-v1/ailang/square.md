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

## Compiler command comparison

We ran each check in a fresh process three times on macOS arm64 with the
same two source files from a clean checkout. Each file contains a bounded
square and an unrestricted square. Both tools proved the former and found
an overflow in the latter. The SEMAPRAX summary identifies the affected
function. AILANG's JSON includes the counterexample. Use `--full` to see
the replayed SEMAPRAX witness.

```sh
ailang verify --json --strict --int-model=int64 square.ail
semaprax verify --contracts square.spx --solver "$PYTHON" --scratch "$TMPDIR"
```

| Local setup | Times in ms | Median in ms | Command tokens | Output tokens |
| --- | --- | ---: | ---: | ---: |
| AILANG 1.10.0 release with Z3 4.12.5 | 290.9, 67.4, 65.2 | 67.4 | 15 | 452 |
| SEMAPRAX debug with z3-solver 5.5.0.0 | 825.0, 829.2, 830.8 | 829.2 | 21 | 111 |

The table uses tiktoken 0.12.0 and o200k_base on the displayed commands
without a final newline and on raw stdout. Both workflows take one
verification command after provisioning their respective tools.
The earlier Python command below also takes one invocation and uses 36 tokens.

```sh
"$PYTHON" -IB scripts/graph_review/verify_contracts.py --record-contracts --source square.spx --compiler "$SPX" --scratch "$TMPDIR"
```

The run order was AILANG, SEMAPRAX, SEMAPRAX, AILANG, AILANG, SEMAPRAX.
Timings include process startup and verification, the local sandbox
launcher for AILANG and interpreter replay for SEMAPRAX. They exclude
installation, compilation of the tools and token counting. Build profiles,
solver versions, output detail and replay guarantees differ. This small
sample measures the local commands only. Follow-up #3854 tracks latency.
