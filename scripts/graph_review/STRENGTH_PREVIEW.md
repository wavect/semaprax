# Check whether a proved edit leaves the result open

Two implementations can both prove `ensures result >= 0` while one
returns zero and the other returns one. The ordinary [body edit
preview](PREVIEW.md) can correctly report a compatible edit. Run
[strength_preview.py](strength_preview.py) when the task also requires
one permitted answer for every admitted input.

## Run and replay

From the repository root, use absolute paths for a trusted compiler,
the [body proof Python environment](BODY_PROOF.md), independent source
snapshots and private scratch space. Reserve a fresh output path.
The commands below are separate invocations. Exits 3 and 4 also produce
complete receipts.

```sh
strength_review() {
  "$PYTHON" -I -B scripts/graph_review/strength_preview.py \
    --compiler "$SPX" --scratch "$SCRATCH" \
    --before "$BEFORE" --after "$AFTER" "$@"
}
strength_review > "$SCRATCH/strength.json"
strength_review --verify "$SCRATCH/strength.json" --compact --max-bytes 2048
```

The driver runs the ordinary body preview from scratch. It proves both
modules, independently recompiles each checked graph and compares the
contracts without requiring uniqueness. The additional check uses those same
finite [order analyses](AGAINST.md), then tries the bounded affine case below
on unsupported rows of the same checked graphs. All candidate
functions count, including new declarations, disconnected helpers and
the entry point. Source files are read only.

| Exit | Decision |
| --- | --- |
| 0 | `clear` requires an ordinary clear preview and a feasible, unique result relation for every candidate function. |
| 2 | Refusal with no report. Invalid source, replay mismatch, tool drift and insufficient output space are examples. |
| 3 | `refuted` preserves an ordinary refutation, including a contract break or replayed candidate failure. |
| 4 | `review` preserves ordinary open questions and also flags an otherwise clear edit that permits multiple answers. |

## Read the rows

The full `semaprax.strength-preview.v1` receipt embeds the ordinary
`preview`, including both proof inventories, tool and compiler digests,
source and graph bindings, contract witnesses and obligation changes.
The compact `semaprax.compact-strength-preview.v1` view retains the
[compact preview fields](PREVIEW.md) and carries the original decision
as `ordinary`. Both forms use `status` for the combined decision.

The same `rows` appear in both forms, ordered by persistent ID. Each row
reports the candidate body `proof`, ordinary contract `relation` and two
assessments. An absent side has a null assessment. A removed declaration
has a null candidate proof.

- `feasibility` is `feasible` when some input is admitted and every
  admitted input has a permitted result. `empty_domain` means no input
  qualifies. `infeasible` includes `empty_result.args` for an input that
  permits no answer. Unsupported predicates and budget exhaustion give
  `unsupported` or `unexamined` with a reason.
- `uniqueness` is `unique` only for a feasible relation. An `ambiguous`
  assessment includes `alternatives.args` and two distinct permitted
  `alternatives.results` for that same input. A relation can also be
  infeasible at another input. Otherwise unresolved uniqueness is
  `unknown`.
- Where comparable, read `inputs` and `permitted_results_on_shared`
  together. Two `equal` relations with ambiguity show an existing
  specification gap. A newly permitted output at a shared input has
  an `added_result` witness. A lost input has a `removed_input` witness.
  Check the ordinary comparison for any inconclusive findings.

The compact `full` digest covers the exact canonical full receipt,
including its final newline, the strength driver digest and the
`affine_evaluator` digest of `smt_compare.py`. `--verify`
recomputes the entire receipt and compares bytes. A compact view cannot
serve as evidence for replay. Both forms have a 4 MiB ceiling and
`--max-bytes` limits the selected output without truncation.

## Bounded affine results

The scalar order fragment covers pure Boolean and signed 64-bit order
predicates with at most four parameters. For a pure function from one
`i64` to `i64`, the preview also recognizes a single `ensures` of the form
`result == e`, `result >= e` or `result <= e`. The bound `e` may use the
parameter, integer literals, negation, addition, subtraction and multiplication
where at least one operand is constant. The preconditions must be order
predicates admitting at most 4,096 inputs in total.

For example, under `requires x >= 0 && x <= 10`, `result == x + 1` gives one
answer for each of 11 inputs. With `result >= x + 1`, both 1 and 2 satisfy
the contract at zero. An inclusive lower bound equal to the largest `i64`
allows only that value. The upper bound works symmetrically at the minimum.

Each constant and each intervening gap forms a cell on which the preconditions
have one truth value. The preview counts admitted integers across the whole
signed range, then evaluates the bound at every admitted input, checking
each intermediate operation. A successful assessment records `affine_inputs`.
Any overflow discards even an earlier ambiguity witness. An empty domain,
unsupported term, excessive domain or exhausted budget leaves uniqueness
unknown. Both snapshots share eight million additional valuation units,
charged by expression size for each cell and admitted input.

This check uses the local evaluator without another solver invocation. It
leaves the ordinary contract comparison, proof statuses and assumptions
intact. Even a unique affine result leaves the overall decision at `review`
when the ordinary comparison is inconclusive.

These are local observations under the [review threat model](THREAT_MODEL.md).
Alternative results describe what the declaration allows. Neither answer needs to
be the actual return value. Intentional underspecification can be valid,
and even a unique answer can violate the intended task. No result grants
edit, publication or runtime authority.

Run the focused tests with `SPX` exported and `TMPDIR` set to private
scratch space. Live cases require the trusted solver environment.

```sh
"$PYTHON" -I -B -m unittest discover -s scripts/graph_review -p test_strength_preview.py
```
