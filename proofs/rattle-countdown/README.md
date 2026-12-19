# rattle-countdown.v1 proof profile

An opt-in sidecar profile (no source syntax change) that proves progress and an
iteration bound for one call-free Copy-scalar countdown loop, and separately
accounts for the interpreter's fuel. Part of #1004; replay facts for #1008.

## Admitted shape (validated from `semaprax graph`, not from source text)

One explicit-`@id`, effect-free, call-free `fn f(p: i64) -> i64` whose
`requires` clauses bound `p` to a finite nonnegative interval (at most 10^6
values), whose body is exactly `let mut c = p; let mut a = <int>; while c > 0 {
<assignments to c or a>; <tail> } a`, plus `fn main() -> i64 { f(<int>) }`.
Loop expressions are literals, the three names, unary `-`/`!`, checked
`+ - *`, `/`/`%` by a nonzero literal, comparisons, lazy `&&`/`||` and `if`
with statement-free arms. Anything else is `unsupported_profile` with the
graph node id. The profile JSON names `c`, `a`, named invariant conjuncts and a
rank as closed JSON terms (`["int",n]`, `["var",x]`, `+ - * neg`, comparisons,
`and or not`).

## Obligations

Per symbolic body path: `initialization/<conjunct>`, `preservation/<conjunct>`,
`arithmetic_safety/<node>:<op>`, `rank_nonnegative_at_entry`,
`strict_decrease`, `rank_nonnegative_on_back_edge`,
`rank_bound_at_initialization` (rank at entry ≤ R, R derived by exhaustive
evaluation over the domain) and `exit_condition` (exit implies `c == 0`).
Each goal is discharged by the supplied Z3 (refutations carry a
`minimize`d counterexample) or by Lean 4.34.0 `omega` (failures are
`unproved`, never `refuted`). The first six justify `max_iterations = R`.

## Fuel

`model.COST_MODEL` restates the interpreter's charging (one step per
expression node, per while-condition check and per `requires` clause). A
Python mirror computes exact steps; every report compares them with the live
interpreter (`run --json --max-steps`, `interpret`) and fails with exit 4 on
any difference. Verdicts: `sufficient_budget`, `observed_exhaustion`,
`unproved_bound`, `unsupported_profile` (plus
`observed_return_below_static_bound`). With `bound_status: proved`,
`observed_exhaustion` is a valid computation given insufficient fuel; a
`termination.verdict` of `non_progressing` needs a concrete reachable state
cycle; otherwise a failed proof is `unproved_bound`.

## Commands

```sh
P=proofs/rattle-countdown
python3 $P/countdown.py pin    --profile $P/profiles/sum.json --source $P/fixtures/sum.spx \
  --compiler target/debug/semaprax --out /tmp/sum.pinned.json
python3 $P/countdown.py check  --profile /tmp/sum.pinned.json --source $P/fixtures/sum.spx \
  --compiler target/debug/semaprax --z3 "$(command -v z3)" \
  --out /tmp/sum.report.json
python3 $P/countdown.py replay --profile /tmp/sum.pinned.json --source $P/fixtures/sum.spx \
  --compiler target/debug/semaprax --z3 "$(command -v z3)" --report /tmp/sum.report.json
SEMAPRAX_COMPILER=$PWD/target/debug/semaprax SEMAPRAX_Z3=$(command -v z3) \
  SEMAPRAX_NATIVE=1 SEMAPRAX_NODE="$(command -v node)" python3 -m unittest discover -s $P/tests -v
```

Use `--lean /path/to/toolchain/bin/lean` (the 4.34.0 binary, not the elan
proxy) instead of `--z3`. Exit codes: 0 proved and consistent, 1 not proved, 2
refusal or drift, 3 unsupported profile, 4 evidence disagrees with execution.

## Limits

Native and Wasm run only for fully proved sources, on `main` only. Negative
controls run only inside interpreter fuel or the bounded Python explorer.
Committed profiles are unpinned templates; `pin` binds a copy. Claims cover
source iterations and interpreter fuel only, not native stack, heap,
scheduling, elapsed time or whole-process liveness.

## Local replay

The two positive profiles discharged with both Z3 and Lean 4.34.0. The fixed
sum driver returns 500500 with 14019 steps and exhausts its fuel at 14018.
The 15 tests include separately pinned drivers at 0, 1 and 1000 for both
loops with interpreter, native and Core Wasm observations. All native and
Wasm comparisons require a proved profile. The variable-cost branching
driver distinguishes the observed count from its upper bound.

For an unsuccessful check, inspect `failed_goals` for the stable function
and obligation name, status and first failing path. These rows have no
strict-law or publication authority. The full report binds the cost model,
source, graph, ranking expression and invariant. Pass identical tool and
observation flags during replay. Use fresh paths for pin and report output.
