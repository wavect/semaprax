# Integer palette trials

Use this profile when an application has meaningful test values beyond
the five default [integer boundaries](PAIR_TRIALS.md), such as zero,
one unit, two units, and common scale factors. It targets one checked
function by persistent ID. It uses the same private compiler and Python
environment as [body proofs](BODY_PROOF.md).

```sh
score_trials() {
  "$PYTHON" -I -B scripts/graph_review/palette_trials.py \
    --compiler "$SPX" --source "$SOURCE" --scratch "$SCRATCH" \
    --target probe.score \
    --value 0 --value 1 --value -1 --value 2 --value -2 \
    --value 10 --value -10 --value 100 --value -100 "$@"
}
score_trials > "$SCRATCH/score.json"
score_trials --verify "$SCRATCH/score.json"
```

With four arguments this example must leave gaps. Exit 4 returns the
report with status `incomplete`. Check the status even after successful
receipt comparison. Exit 0 means every requested single and pair has an
execution and all observed outcomes returned. Exit 3 means at least one
selected execution failed or exhausted a limit. Exit 2 signals refusal,
including malformed values, unsupported functions, stale evidence, tool
or input drift, and budgets too small for the entire response.

## Selection

- Supply 1–9 distinct signed i64 values in canonical ASCII decimal,
  preserving caller order. Leading zeroes, plus signs, negative zero and
  separators are invalid. The same palette applies to every argument.
- The [planner](palette_trials.py) accepts the bounded pure scalar graph
  profile with 1–4 i64 inputs and up to eight preconditions. Z3 evaluates
  concrete substitutions, with safety checked before each predicate.
  This mode makes no satisfiability queries. Selected inputs pass a
  second concrete check before the interpreter sees them.
- For a palette of length `n`, vary `s` then `i` from zero through
  `n - 1`. Select the first columns of
  `(i, i + s, 2i + s, 4i + s)` modulo `n`. Repeat the schedule once per
  column pair, copying the left index to the right. Also include all-equal
  vectors. Deduplicate in generation order. The largest schedule has at
  most `7 × 9² + 9 = 576` candidates before deduplication. The screening
  limit is 625. Four independent arguments would have 6,561 possible
  vectors at this palette size.
- Repeatedly select the admissible vector with the most new single and
  pair assignments, breaking ties by schedule order. Stop after 16 distinct
  selections or when no candidate adds coverage. A gap may reflect the
  schedule, a precondition or the execution budget. No gap establishes
  that an input is impossible.

For nine values, each column in the first shift visits every value once.
For four independent inputs the first two shifts offer unique pairs for
each pair of columns. Six pairs per execution give a ceiling of 96 pairs
in 16 runs. If the first two inputs must match, those columns can realize
only nine distinct pairs. This lowers the ceiling to 89. The
[construction tests](test_palette_trials.py) check both figures and
independently reconstruct the gaps. Other sizes and constraints can
yield lower coverage.

## Evidence

`semaprax.palette-trials.v1` binds compiler, tool, source and graph
digests, revision, target, arity and ordered palette. The report carries
no edit authority. `candidates` counts screened vectors and `valid`
counts the ones passing the concrete guards. Each trial carries argument
strings, the checked outcome and a digest of the interpreter response.
Failed executions still exercised their input assignments.

The `coverage` object records `singles`, `pairs`, `single_hits` and
`pair_hits`. The two gap lists use independent zero-based indices.
For `single_gaps`, enumerate parameters in declaration order and then
the palette in caller order. For `pair_gaps`, enumerate parameter pairs
lexicographically with the smaller parameter index first. For each pair,
enumerate both values in palette order with the right value varying
fastest. Taking the complement of each gap list reconstructs all reached
assignments. Retain 64-bit precision when reading the JSON palette.

`--verify` regenerates the entire receipt, including interpreter
observations, and compares exact bytes. `--max-bytes` limits the whole
response. Complete single and pair coverage still leaves interactions
among three or more arguments and values outside the palette untested.
