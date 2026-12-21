# Did this edit fix the failing call?

Use this read-only comparison for two trusted, standalone modules with the
same persistent function ID, ordered parameter names and types, and result
type. The selected function must be effect free with one to eight by-value
`bool` or `i64` parameters, a scalar result of either type and a postcondition.
Both modules must pass the [pair audit](PAIRS.md) admission checks.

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
search and independently plans boundary pairs. `--max-cases` (1 through 256,
default 16) limits each search and each boundary plan separately.
`--midpoints` adds lower median ranks to the boundary sets.

Take the old plan in order, then its original and reduced counterexamples
and first runtime witness when present. Repeat for the candidate. Keep the
first occurrence of each argument vector and retain all its origins. Execute
each vector on **both** revisions, even if it is outside one inferred domain.
There are at most `2 × (max_cases + 3)` distinct vectors. Each concrete
contract failure also goes through interpreter receipt verification. Guided
reduction has its own probe limit.

The full `semaprax.boundary-delta.v1` JSON records source, compiler, graph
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
| `new_failure` | Return or rejection | Failure |
| `lost_input` | Return | Rejection |
| `remaining_failure` | Failure | Failure, possibly different |
| `changed_result` | Return | Different scalar result |
| `repaired` | Failure | Return |
| `gained_input` | Rejection | Return |
| `rejected_both` | Rejection | Rejection |
| `same_return` | Return | Equal scalar result |

The first present category among the first five decides. Otherwise, a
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

## Bounded response and verification

Each source is limited to 1 MiB and the full report to 4 MiB.
`--max-bytes N` (1 through 4194304) emits a
`semaprax.boundary-delta-brief.v1` response including its final LF. It
keeps the full receipt digest, decision, plan sizes and every count, then
the longest fitting prefix of whole examples in table order, with stable
ties. Equal returns never consume example space. `omitted` counts remaining
non-equal rows. An undersized header budget fails.

Keep the full receipt to replay. `--verify` takes an absolute path, repeats
the analysis from the caller's inputs and compares the full bytes including
LF before emitting either view. A brief, a digest alone or a stale receipt
cannot substitute for that file.
