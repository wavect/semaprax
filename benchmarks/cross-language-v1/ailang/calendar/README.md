# Gregorian calendar experiment

The pinned [AILANG task](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/benchmarks/contract_leap_year.yml)
specifies the exact Gregorian predicate and an inclusive 28–31 postcondition
for a valid month. The small [AILANG](calendar.ail) and [SEMAPRAX](calendar.spx)
functions implement those obligations. The harness normalizes Boolean
answers to integers 0 and 1 and runs the seven requested values individually.
It also checks an independent cycle, both precondition boundaries and a
deliberate century error.

## Reproduce

Use the [local tool setup](../README.md). Provide a local AILANG checkout
containing the pinned task and the v1.1.0 release executable, trusted
SEMAPRAX, Z3 and Node paths, and an existing empty scratch area. The harness
executes external programs and generated code. It does not install dependencies.

```sh
python3 -I -B benchmarks/cross-language-v1/ailang/calendar/compare.py \
  --compiler "$SPX" --ailang "$AILANG" --node "$NODE" --z3 "$Z3" \
  --scratch "$SSD_TMP" --upstream "$AILANG_SOURCE" > "$SSD_TMP/calendar.json"
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/ailang/calendar -p test_compare.py
```

For each case, `ailang run --entry main --verify-contracts calendar.ail`
uses the evaluator. SEMAPRAX runs `run calendar.spx` and two builds with
`build calendar.spx --target native -o app` and
`build calendar.spx --target wasm -o pkg`. The native executable and the
repository's Core Wasm runner execute once per case. Observations include
the checked program's process status and both output hashes, and the Wasm
result. A successful process exit alone never satisfies a contract control.

Each 40-year program adds 480 indicators worth individually either 0 or 1.
For the total to reach 480, every equality must hold. Python's
`calendar.monthrange` supplies the expected days for all 4,800 months in
1600–1999. Each February expectation is passed explicitly. The harness
checks that the other eleven month lengths are constant within each batch.
A lower count would identify a failing batch without locating its first
month. These are ten observations per lane, not 4,800 process launches.
The host calendar, generation logic and compiler behavior remain assumptions.

For February 1900, `ai-check --strict` checks the correct and faulty modules.
The evidence includes proof counts, numeric-model qualifications and the
actual counterexample. An extra `--bytecode` invocation with runtime checks
requested must refuse with CTR004 on this release. The unchecked VM is
run separately to exhibit the wrong answer. See [local observations](local.json).
The offline tests reject missing, reordered and contradictory cases. Full
verification requires executing the harness. Timing fields and tool hashes
are machine-specific. Digests do not authenticate an edited archive.

The [separate periodic analysis](../../../../scripts/graph_review/PERIODIC.md)
checks [all classes](periodic.json) and replays the
[shortcut](shortcut.spx) as an [interpreter counterexample](shortcut.json).
This extra check models signed inputs beyond the concrete calendar cycle.
