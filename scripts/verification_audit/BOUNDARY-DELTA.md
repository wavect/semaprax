# Did this edit fix the failing call?

Use this read-only comparison for two trusted, standalone modules with the
same persistent function ID, ordered parameter names and types, and result
type. The selected function must be effect free with one to eight by-value
`bool` or `i64` parameters, a scalar result of either type and a postcondition.
Both modules must pass the [pair audit](PAIRS.md) admission checks.

For standalone providers without a main function, the [backend comparison](BACKEND-DELTA.md)
also executes the shared inputs through native and Core Wasm builds.

## Keep higher-order witnesses in scope

Pass `--strength 3` or `--strength 4` on both the initial review and
replay to use the [higher-order planner](PAIRS.md#detect-a-three-way-failure)
for each revision. The default remains 2. Higher strengths use
`semaprax.interaction-delta.v1` and `semaprax.interaction-delta-brief.v1`.
Both record the requested strength, even when it exceeds the number of
parameters. The two plans report their own totals. The driver runs
every distinct selected input against both revisions, so changing a
precondition cannot remove an old failing case from the comparison.

For [triple.edge](../../benchmarks/cross-language-v1/intent/triple.spx),
use strength 3 and a 16-case budget. Returning `x` on the faulty branch
satisfies the old postcondition and yields `repaired`. Raising the lower
bound from 0 to 2 instead excludes the witness and yields
`masked_failure`. Neither result describes unobserved values.

## Reproduce the hidden failure

Supply absolute paths for the trusted compiler and an existing private
scratch directory. Use a fresh directory for this example. Run the commands
individually from the repository root.

```sh
tool=scripts/verification_audit/boundary_delta.py
old="$PWD/benchmarks/cross-language-v1/intent/wide.spx"
sed 's/x <= 100/x <= 99/' "$old" > "$SCRATCH/narrow.spx"
set -- --compiler "$SPX" --before "$old" --after "$SCRATCH/narrow.spx" \
  --function wide.edge --scratch "$SCRATCH"
python3 -I -B "$tool" "$@" > "$SCRATCH/full.json"
python3 -I -B "$tool" "$@" --verify "$SCRATCH/full.json" --max-bytes 2048 --strict
```

The second command that runs the audit exits 1. Its first example shows
the old postcondition failure at `(100, 100)` and the candidate precondition
that excludes that call. Three formerly successful calls are excluded too.
The [review](../../docs/RATTLE-TWENTY-FIFTH-REVIEW.md) also tests a repair.

## What gets executed

The driver checks separate private copies. For each revision it runs guided
search and independently plans boundary interactions. `--max-cases` (1 through 256,
default 16) limits each search and each boundary plan separately.
`--midpoints` adds lower median ranks to the boundary sets.
Supply each option once and spell each limit as positive ASCII decimal
digits without leading zeros. Abbreviations are refused.

Take the old plan in order, then its original and reduced counterexamples
and first runtime witness when present. Repeat for the candidate. Keep the
first occurrence of each argument vector and retain all its origins. Execute
each vector on **both** revisions, even if it is outside one inferred domain.
There are at most `2 × (max_cases + 3)` distinct vectors. Each concrete
contract failure also goes through interpreter receipt verification. Guided
reduction has its own probe limit.

The default `semaprax.boundary-delta.v1` JSON records source, compiler, graph
and tool bindings, search evidence, plan sizes, rows and counts. Each row
holds typed interpreter evidence on both sides. A plan's `planned` counts
scheduled interactions. Only a fresh invocation supplies evidence. Source,
snapshot or tool drift, different signatures, unsupported frames, malformed
evidence and failed replays refuse the comparison.

## Reading the decision

A failure means a postcondition or runtime failure, including a rejected
nested call. A rejection means a failed entry precondition.

| Row category in priority order | Before | After |
| --- | --- | --- |
| `masked_failure` | Failure | Rejection |
| `original_violation` | Failure | Return rejected by an original postcondition |
| `new_failure` | Return or rejection | Failure |
| `lost_input` | Return | Rejection |
| `remaining_failure` | Failure | Failure, possibly different |
| `changed_result` | Return | Different scalar result |
| `unverified_repair` | Failure | Return with an inconclusive original contract check |
| `repaired` | Failure | Return satisfying the original postconditions |
| `gained_input` | Rejection | Return |
| `rejected_both` | Rejection | Rejection |
| `same_return` | Return | Equal scalar result |

The first present category through `unverified_repair` decides. Otherwise, a
rejection on both sides, an empty plan or an unscheduled obligation makes
the comparison `incomplete`. Remaining comparisons are `repaired` if a
failure became a return, or `preserved` otherwise. Strict mode exits 0 for
those last two decisions and 1 for other reports. Default mode exits 0
for any report. Refusal exits 2.

These are finite observations. A changed result can be intentional. A
weaker postcondition can admit a wrong result, and unsampled interior
values can still fail. Review the clauses themselves before accepting a
repair. This audit grants no permission to edit, execute a supplied plan
or publish an artifact.

## Check the old promise and compare alternate answers

When a failure turns into a return, the driver checks the candidate answer
against the **original** postconditions once it establishes input admission.
For a runtime or nested failure it checks the original entry guards first
because the original body might never have started. A recursive call with
different arguments counts as nested even when the failing function ID
matches the selected ID. If the evaluator cannot confirm that the original
guards passed, the row is `unverified_repair` and receives no alternate-result
challenges. The `original_check` field identifies the phase and outcome.

To probe for weakening even when the answers stayed the same, add
`--challenge-results N` to both generation and replay. The budget of
1 through 4096 counts **pairs** of substitutions across calls that
returned on both sides and verified repairs. A repair is eligible only after
the original input and returned value have passed the original obligations.
The checker generates alternatives around the new return. Unverified repairs
are excluded. Each pair uses one identical input and result
against the two checked graphs. Every eligible call gets its first
alternative before any gets a second, in the original row order.

For equal results the pool follows [compiler result mutation](../../docs/PROPERTY-MUTATIONS-V1.md).
Try the Boolean complement, or the integer predecessor, successor, integer
arguments, 0, −1, 1 and both signed 64-bit bounds. Omit the common answer,
out-of-range neighbors and duplicates. When the answers differ, start with
both actual values and consider neighbors of both. No source is rewritten.

| Challenge | Old clauses | New clauses |
| --- | --- | --- |
| `new_permission` | Rejected | Accepted |
| `inconclusive` | Either evaluation could not decide | |
| `restricted` | Accepted | Rejected |
| `shared_permission` | Accepted | Accepted |
| `both_reject` | Rejected | Rejected |

After the priority decisions above, a new permission yields `weakened`.
Otherwise an empty, skipped or inconclusive challenge set prevents a clean
verdict. The ordinary plan can still be incomplete. A shared permission
may reveal an existing underspecification. Review `challenges.counts`
even when the verdict is `preserved`.

The bounded [graph evaluator](../graph_review/call_eval.py) checks clauses
in order with lazy Boolean evaluation and checked arithmetic. It admits
up to 32 clauses per phase and 10,000 evaluation steps per assessment.
Nested calls use its acyclic scalar profile with up to four parameters.
A trap, a nested contract failure or unsupported syntax is inconclusive.
The interpreter supplies the original calls. The graph evaluator alone
checks substitutions. These finite checks cannot prove uniqueness.
For pure scalar functions with checked bodies, use
[arithmetic refinement](../graph_review/REFINEMENT.md) to search the
entire modeled domain for a second answer.

## Bounded response and verification

Each source is limited to 1 MiB and the full report to 4 MiB.
`--max-bytes N` (1 through 4194304) emits a bounded response.
The default schema is `semaprax.boundary-delta-brief.v1`. The limit includes the final LF. The brief
keeps the full receipt digest, decision, plan sizes and every count, then
the longest fitting prefix of whole examples in table order, with stable
ties. Equal returns and alternatives rejected on both sides consume no
example space. For `weakened` and `incomplete` the challenge examples come
first. Other decisions show concrete changes first. `omitted` counts
unprinted examples. `challenges.skipped` counts unexecuted substitutions.
An undersized header budget fails.

Keep the full receipt to replay. `--verify` takes an absolute path, repeats
the analysis from the caller's inputs and compares the full bytes including
LF before emitting either view. A brief, a digest alone or a stale receipt
cannot substitute for that file.
