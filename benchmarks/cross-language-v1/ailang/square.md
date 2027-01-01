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

### Compiler identity checks and compact failures

We repeated the comparison for #3854 and #3855 on the same host, with
the same tool versions, flags and tokenizer. For a second workload,
remove only the unconstrained function and its annotation in a private
copy of each source, keeping both filenames. Every reported time below
starts a fresh process. For each workload the order was A, B, C, C, A,
B, B, C, A. Operating system caches remained available across repetitions.

| Workload | Tool | Times in ms | Median in ms | Output tokens |
| --- | --- | --- | ---: | ---: |
| Overflow | A · AILANG release | 311.4, 81.2, 105.9 | 105.9 | 452 |
| Overflow | B · SEMAPRAX debug at `9251b939c9` | 13998.3, 919.7, 927.1 | 927.1 | 111 |
| Overflow | C · SEMAPRAX debug with byte comparison | 540.1, 610.0, 696.0 | 610.0 | 111 |
| Bounded only | A | 69.8, 52.9, 50.4 | 52.9 | 258 |
| Bounded only | B | 512.2, 511.5, 498.2 | 511.5 | 102 |
| Bounded only | C | 448.4, 443.3, 435.0 | 443.3 | 96 |

B's first launch used a fresh filesystem copy and was an outlier. We kept
it in the table. The new medians fell 34% and 13% respectively. AILANG
remained faster on both checks. Digest contents can change token counts
even when the byte length stays fixed.

To include a witness in the summary, append `--explain` to the SEMAPRAX
command above. One additional overflow run took 654.9 ms. Its 189 output
tokens included the checked input `Input { count: 3037000500 }`, phase
`body` and arithmetic status code 3. It had the same receipt digest as
the 111-token summary. The tools report different details and witnesses.

In a separate instrumented process, importing the verifier took 53.3 ms.
We ran the new checker twice against the same 277889664-byte executable,
first with streaming hashes throughout and then with byte comparison.
The five compiler reads took 105.9, 105.8, 110.4, 107.2 and 106.8 ms with
hashing. Retaining one immutable copy took 116.1 ms for the initial read
and hash, then 21.3, 20.6, 20.7 and 20.5 ms to compare through EOF.
The initial graph snapshot including the first read took 129.4 and
145.1 ms respectively. Replay including the wrapper graph took 391.9
and 138.3 ms. Total verifier times excluding imports were 774.5 and
342.8 ms. These intervals overlap. The full receipts matched byte for
byte. The improvement costs up to 320 MiB of temporary memory per
invocation. This profile shares Python imports across checks and cannot
predict released startup latency.

See [repeated edits with optimized builds](contract-session.md) for #3859.
