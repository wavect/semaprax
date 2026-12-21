# Which combinations of boundary values actually returned?

Use the compiler's [guided domains](../../docs/PROPERTY-GUIDED-V1.md)
to choose arguments, then run each chosen call through
[the interpreter](../../docs/INTERPRETER-V1.md#locate-a-failed-contract).
This local audit accepts a checked standalone module and a persistent,
pure scalar function with a postcondition and one to eight by-value
`i64` or `bool` parameters. Supply trusted absolute paths to the compiler,
source and existing scratch directory.

## Example

The [wide example](../../benchmarks/cross-language-v1/intent/wide.spx)
violates its contract only at the upper corner. From the repository root,
run these commands separately. Both return exit 1 because the defect is
reproducible. The second verifies the first response before printing a
compact verdict.

```sh
tool=scripts/verification_audit/pairs.py
set -- --compiler "$SPX" --scratch "$SCRATCH" --function wide.edge \
  --source "$PWD/benchmarks/cross-language-v1/intent/wide.spx"
python3 -B -I "$tool" "$@" --strict > "$SCRATCH/pairs.json"
python3 -B -I "$tool" "$@" --strict --brief --verify "$SCRATCH/pairs.json"
```

## How to read the report

For each parameter take the least and greatest allowed values and their
adjacent allowed neighbors. Skip excluded values when counting ranks.
Deduplicate short axes. `--midpoints` adds the lower median of the
admitted ranks. An empty axis yields no interactions and cannot pass.

Each value in isolation and each pair of values on distinct axes is a
coverage obligation. For two inputs ranging from 0 through 100 the four
values per axis produce 8 singles and 16 pairs. Adding the median yields
10 singles and 25 pairs. Obligations in the full JSON use zero-based axis
indices alternating with integer values. Boolean false and true are
encoded as 0 and 1 there. Call arguments use typed scalar strings.

Seed each row with an uncovered interaction, prioritizing the number
of new individual values and then the largest interaction. Prefer extremes,
then the median when enabled, and break ties deterministically.
Fill the other axes in order by prioritizing unused values and then
new interactions with the assigned values. This schedules opposite
corners first when every axis has at least two values.
Continue until all interactions are scheduled or the case budget runs
out. This deterministic heuristic does not compute a minimum cover.
By default it represents at most 740 obligations for eight five-value axes.
Seed scores can only decrease. A priority queue stores upper bounds and
refreshes a stale leader before selection. Ties still use the full tuple.

`--max-cases` accepts 1 through 256 and defaults to 16. The same number
bounds each of two separate operations, the initial guided search and the
planned interpreter calls. Guided results include their own probe counts.
The full report preserves that search and each concrete failure-site
receipt. `planned` counts interactions scheduled and `covered` counts
only those exercised by calls that returned. `uncovered` includes pairs
ruled out by correlated preconditions as well as missing or failed
observations. Such a pair may be infeasible. A failed precondition at
the selected function, a postcondition violation and a runtime failure
are counted separately. A failure from a nested precondition is a runtime
failure.

The verdict gives priority to a counterexample and then a runtime failure
from either operation. Otherwise it requires nonempty coverage of every
obligation and no rejected call. Strict mode exits 1 for any other
verdict. Without it an emitted report exits 0. Request or evidence refusal
exits 2. A covered boundary set can miss interior defects and interactions
above the requested strength.

The driver rechecks the supplied files and private snapshot, binds the
tools and source, and limits the full record to 4 MiB. `--brief` retains
its digest. `--verify` needs an absolute path to the exact full record
including LF and runs the same user-specified invocation again. Neither
mode grants permission to run arbitrary commands from evidence.

The driver checks the guided product, counters, strict exit and witnesses.
It matches each call to the requested scalar arguments and result type and
checks the failure status, owner, clause and UTF-16 source range. A contract
failure additionally needs exact interpreter replay. For edits, use
[paired boundary review](BOUNDARY-DELTA.md) to keep old inputs in scope.

## Detect a three-way failure

The [three-argument example](../../benchmarks/cross-language-v1/intent/triple.spx)
violates its contract only at `edge(1, true, false)`. The default planner
returns nine successful calls that cover all 28 single and pair obligations.
Adding triples with the same case budget reaches the defect. Run each
invocation separately. The first succeeds and the other two exit 1.

```sh
tool=scripts/verification_audit/pairs.py
set -- --compiler "$SPX" --scratch "$SCRATCH" --function triple.edge \
  --source "$PWD/benchmarks/cross-language-v1/intent/triple.spx" --max-cases 16 --strict
python3 -I -B "$tool" "$@" --brief
python3 -I -B "$tool" "$@" --strength 3 > "$SCRATCH/triple.json"
python3 -I -B "$tool" "$@" --strength 3 --verify "$SCRATCH/triple.json" --brief
```

`--strength 2` keeps the default pair report. Strength 3 adds triples
and 4 adds both triples and quadruples. The planner includes each level
up to the function arity. It generates projections of boundary ranks
without building the Cartesian product of all eight axes. With five
values per axis, the maximum obligation counts at strengths 3 and 4
are 7,740 and 51,490. The case and report budgets do not grow. A large
uncovered list can exceed the 4 MiB limit even with `--brief`, because
the full record must exist before its digest can be reported.

Higher strengths use `semaprax.boundary-interactions.v1` or
`semaprax.boundary-interactions-brief.v1`. Both bind the requested
`strength` and give `obligations`, `planned` and `covered` for each
interaction `size` in `levels`. An uncovered triple such as
`[0,1,1,1,2,0]` pairs each axis with its value. This one records the
failed call in the example. All of its pairs were covered by other
returning calls. A higher strength can select different rows, so compare
the actual coverage at each level under tight budgets.
