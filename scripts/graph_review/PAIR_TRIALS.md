# Boundary-pair trials

`pair_trials.py --compiler /absolute/semaprax --source /absolute/file.spx
--scratch /absolute/private-dir` checks a verified standalone source. For each
supported scalar function it constructs a domain target, each argument's fixed
boundary values (booleans: false/true; i64: minimum, -1, 0, 1, maximum), then
all pairs of boundary values on distinct arguments. Targets are ordered by
parameter index and boundary order. An empty target denotes the full domain;
each other target lists `[parameter_index, value]` assignments.

Each target asks the bounded solver for safe ordered preconditions and its
assignments. `sampled` means a witness was generated and sent through the live
checked interpreter, `unreachable` means the solver reported unsatisfiable for
that concrete target, `unknown` is a solver unknown, and `unattempted` is beyond
the query or witness cap. Witness indices refer to the full row's trial list. `covered_by` records all samples that satisfy each concrete target, including samples found incidentally when the target was unknown or unattempted. Every witness is independently checked against all ordered safe preconditions and its target.
No claim is made about values between boundaries. Samples are deduplicated.
At most four parameters, 96 solver queries and 16 distinct witnesses are
allowed per function; the module is limited to 16 functions and 64 total
witness executions (excess refuses the whole report); unsupported shapes have no target inventory. A failed
interpreter outcome is a failure, an unknown, limit or unsupported shape is
incomplete. An empty domain is not a successful sample. Sampling does not
prove behavior or establish branch coverage.

The full `semaprax.pair-trials.v1` receipt binds compiler, tool, source and
checked graph, and contains targets and interpreter observations. `--compact`
produces `semaprax.compact-pair-trials.v1`, a full-receipt digest, counts by
target status and all unknown/unattempted targets not covered by an actual sample. Counts retain solver states even when samples cover them incidentally. It refuses
rather than silently omit gaps if the byte budget is too small. `--verify`
accepts the full receipt only and regenerates all evidence before exact byte
comparison. Exit 0 means sampled, 3 failure, 4 incomplete, 2 refusal; a report
with an empty domain is incomplete overall. Neither report grants authority.
Run focused tests with `SPX` and private SSD `TMPDIR` set.

## Check interactions of more than two arguments

Use `--packed --strength 3` for triples or `--packed --strength 4` for
four simultaneous assignments. The default strength is 2. Higher strengths
require packing. Existing targets stay first. Each extra level orders the
parameter subsets lexicographically, then walks the Cartesian product of
their boundary lists with the final parameter changing fastest. A function
with fewer parameters stops at its arity.

The budgets above stay fixed. Three Boolean inputs have 27 targets at
strength 3 and eight complete assignments. Four integer inputs have
171, 671 and 1,296 targets at strengths 2, 3 and 4. Sixteen executions cannot
reach all of them. A higher strength changes the selection strategy and
may leave other targets uncovered. Inspect the remaining gaps.

Use the same strength on replay. The full and compact reports use
`semaprax.packed-interaction-trials.v1` and
`semaprax.compact-packed-interaction-trials.v1`, each with the integer
`strength`. The [coverage map](TRIAL_MAP.md) reconstructs the target
order from this field. The [four-integer recount](pair_coverage.py)
independently checks the inputs, hits, solver work and packing prefix.
At strengths 3 and 4, `hits_by_size` counts covered targets at each size,
starting with the domain at index zero.

## Pack several targets into each execution

Pass `--packed` to [pair_trials.py](pair_trials.py) when the sample cap
leaves too many gaps. The default retains the original target-by-target
strategy. In either mode, reuse the same flags for verification.

```sh
packed_pairs() {
  "$PYTHON" -I -B scripts/graph_review/pair_trials.py \
    --compiler "$SPX" --source "$SOURCE" --scratch "$SCRATCH" --packed "$@"
}
packed_pairs > "$SCRATCH/pairs.json"
packed_pairs --compact --verify "$SCRATCH/pairs.json"
```

Exit 4 is expected when the budget leaves targets open. The result can
still guide a reviewer to missing cases. Exit 2 discards the response.

The packed strategy screens the Cartesian product of the boundary sets.
This costs up to 625 concrete candidate checks per function in addition
to the existing budgets. A candidate must satisfy each precondition's
safety guard and predicate in order. A skipped tuple says nothing about
the reachability of a partial assignment. For example, an argument
required to equal 42 passes none of the five integer boundaries. The solver
can still produce a domain witness at 42.

At each step choose a safe vector covering the most currently uncovered
targets. For integers, prefer the following order when gains tie. Index
the five boundaries from 0 to 4. For shifts `s` from 0 to 4 and then
indices `i` from 0 to 4, take the columns
`(i, i + s, 2i + s, 3i + s)` modulo 5. Columns that are identical across
the admissible boundary table share one index sequence. This affects
priority only. Remaining candidates and mixed-type vectors follow the
original Cartesian order.

For four independent integers, any two of these columns determine both
indices uniquely. Each of the first 16 vectors therefore adds six fresh
pair targets. The first five cover all 20 single targets. Together with
the domain this reaches 117 of 171 targets. No 16 executions can reach
more, because each run covers at most six pairs. With `x == y`, only
five values of that particular pair are possible, reducing this bound
to 106. Arbitrary constrained or mixed tables have no optimality claim.

Every selected vector is rechecked independently before interpretation.
For remaining targets the solver can supply non-boundary completions
within the original 96-query and 16-witness limits. Only an unsatisfiable
solver query can mark a target unreachable. Solver unknowns stay visible
even when later samples happen to cover the same target. If all slots
are spent, remaining gaps are unattempted. This can leave more targets
unclassified than a run that spends its budget resolving constraints.

### Packed evidence

The full schema is `semaprax.packed-pair-trials.v1`. Each supported row
includes the ordered `parameters` type names and a `packing` record.

| Field | Meaning |
| --- | --- |
| `candidates` | Number of complete boundary vectors |
| `tested` | Vectors screened against the ordered preconditions, including vacuous checks |
| `accepted` | Distinct vectors selected by packing, forming the prefix of the interpreter trials |
| `solver_queries` | Residual solver requests, also marked by `queried` on individual targets |
| `covered` | Number of targets reached by one or more interpreter inputs |

Unsupported functions have null `parameters` and `packing`. Compact
`semaprax.compact-packed-pair-trials.v1` rows keep both fields. Each
remaining gap is `[zero_based_target_index, status]`. Reconstruct the
inventory in the order at the start of this document. Pair positions
are lexicographic, with the second value varying fastest. An unknown
with an incidental hit still counts as unknown and has no uncovered gap.
The receipt digest binds the full report including the strategy.
Verification rejects ordinary evidence in packed mode and vice versa.

[Independent accounting](pair_coverage.py) reconstructs all 171 four-integer
targets, every hit and the solver budget from the ordered interpreter
inputs and target decisions. The [focused tests](test_pair_packing.py)
cover both bounds, constrained completions, unsupported witnesses, mixed
parameters, compact indices and exact strategy replay.
