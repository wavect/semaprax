# Solver-guided finite mutation suite

`mutant_suite.py --compiler /absolute/semaprax --baseline /absolute/base.spx
--target stable.id --scratch /absolute/private-dir --candidate a=/absolute/a.spx
--candidate b=/absolute/b.spx` compares up to eight named candidates. The
ordinary checked graphs must admit a body-only change and the same contract
dependency interfaces. Invalid candidates remain invalid, never kills. This
route supports the pure scalar fragment accepted by `body_terms` and the
checked interpreter. Each candidate gets one solver query in name order before
the interpreter runs. Its query seeks a safe body difference under the
baseline's ordered safe preconditions. Unsupported and unknown are explicit.
An unsatisfiable result concerns only this modeled fragment and safe bodies.

Each generated argument tuple is independently checked and solver-pinned, then
replayed on the baseline and every admitted candidate with the real compiler
interpreter. The complete matrix keeps actual outcomes and distinguishes changed
returns, observed postcondition failure and inconclusive runtime failures.
Only the first two are kills. The deterministic exhaustive subset search selects
a minimum-cardinality cover of **observed killed candidates within this finite
witness pool**, with lexicographic tie breaking. It does not claim a globally
minimum test suite or that survivors are equivalent. Invalid, unsupported,
unknown and not-killed candidates remain visible. At most eight candidates,
eight distinct witnesses and 72 interpreter executions are allowed. An empty
pool yields an empty selection rather than a successful all-candidate claim.

The full `semaprax.mutant-suite.v1` receipt binds inputs, graph, compiler and
tools. `--verify /absolute/full.json` regenerates every observation and checks
exact bytes. It has no authority to alter source or apply edits. Exit 0 means
all supplied candidates were observed killed. Exit 4 is incomplete and 2 is refusal.
Run focused tests with a trusted `SPX` and private SSD `TMPDIR`.

`--max-executions N` sets a 0–72 execution budget. For each witness in pool
order the baseline runs once, then admitted candidates run in name order until
the budget is exhausted. Remaining cells are `unattempted`, never survivors.
The receipt records actual solver checks, execution count and configured budget.
Candidate observations distinguish invalid, untested, inconclusive, not killed
and killed. If an interpreter returns the same value for a candidate's own
solver-predicted distinguishing input, the command refuses the report.

`--compact` returns `semaprax.compact-mutant-suite.v1` with the full receipt's
digest, candidate classifications, budget and finite-pool selection, including the selected argument vectors. A satisfiable result costs a second solver check for the pinned model. The total is bounded by 16 checks.
`--max-bytes N` caps either output and refuses rather than truncating it.
`--verify` always accepts the full receipt, including in compact mode.
