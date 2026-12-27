# Review the contracts of two modules

A verification pass only tells you about the specification submitted with
that revision. Use `against.py` to check whether a proposed repair also
changed the specification. Keep the two source snapshots independent.
The program never invokes Git, edits a file or accepts a graph from stdin.
Read the [threat model](THREAT_MODEL.md) before interpreting results.

## Run and replay

Use trusted absolute paths, including a private scratch directory as
`TMPDIR`. A nonzero result can still contain a complete report.

```sh
D=scripts/graph_review
python3 -I -B "$D/against.py" --compiler "$SPX" \
  --before "$BEFORE" --after "$AFTER" > "$TMPDIR/contracts.json"
python3 -I -B "$D/against.py" --compiler "$SPX" \
  --before "$BEFORE" --after "$AFTER" --verify "$TMPDIR/contracts.json" \
  --compact --max-bytes 4096
```

| Exit | Meaning |
| --- | --- |
| 0 | All admitted comparisons are compatible under the selected policy. |
| 1 | Invalid data, compilation failure, stale evidence, tool error or response overflow. No receipt is returned. |
| 2 | Invalid CLI syntax. |
| 3 | At least one break. Check all `incomplete` arrays for additional open questions. |
| 4 | Inconclusive, with no established break. |

A caller requesting unique results must supply `--require-unique` on
both invocations. This policy applies to **every** feasible function
in the proposed module, including helpers and the entry point. Without
this flag, ambiguity alone is informational. An empty set of outputs
cannot establish uniqueness.

## Read the evidence

The command compiles each snapshot once. It uses the checked [module
inventory](README.md#module-wide-policy-and-change-review) and reports
the union of persistent function IDs in lexical order, including disconnected
functions. Automatic identities, unsupported callable inventories and
unknown call targets refuse the review. Changed non-function metadata
leaves the module comparison incomplete. The scope is a standalone
module, without package resolution, exported API discovery or Git history.

- A removal or a function rename under the same ID breaks the interface.
  A new ID gets a separate row and an assessment of its own specification.
  Ordered parameter and result types and ownership must match. Parameter
  names are displayed but matching is positional.
- Expanding a matched function's declared effects is a break. Both added
  and removed effects remain visible. Effectful functions lack a logical
  comparison in this profile. Effects on a new ID have no prior counterpart.
- For supported functions, [positional comparison](CONTRACT_ORDER.md)
  asks whether the new domain contains the old domain and whether each
  newly permitted result at a shared input was permitted before. A lost
  input or newly permitted result carries a witness. Empty domains,
  missing shared inputs and accepted inputs with no possible result make
  that comparison inconclusive. A counterexample to a contract implication
  describes permitted behavior. Use [body trials](BREAK_BODY.md) for
  actual interpreter observations.
- A clause is `essential` when an example satisfies the other clauses
  but violates that clause. An output example must also satisfy the
  original preconditions. If the remaining premises are impossible the
  clause is `vacuous`. Otherwise absence of such an example means
  `redundant`. Two duplicate clauses can each be individually redundant.
  The [joint review](JOINT_STRENGTH.md) finds a smallest set of those clauses
  whose combined removal would admit a new input or result.
  Removing both together can change behavior.
- `empty_domain` means there is no admitted input. `infeasible` means an
  admitted input has no permitted output. `feasible` requires at least one
  admitted input and at least one possible result for every such input.
  `ambiguous` includes one input with two distinct permitted outputs.
  Feasibility and ambiguity describe the declaration independently of
  termination, runtime effects and body behavior.

## Finite analysis over the full scalar order domain

The profile accepts pure functions with up to four value parameters and
a value result, all `i64` or `bool`. It uses the integer-order parser,
including checked constant folding. Comparisons, Boolean combinations
and direct slots are supported. Calls, projections and variable arithmetic
in predicates remain unsupported. For example, `x + 1 > 0` is outside
this profile. Use [bounded SMT review](SMT.md) when its different bounds
and trusted solver fit the task.

For `k` integer inputs, the strength check keeps the signed endpoints,
the constants, and up to `3k + 2` integer representatives from each end
of every gap. To see why, place distinct argument values in sorted order
between two anchors. Distances of one, two or at least three distinguish
zero, one or at least two spare integers. If all distances are short,
the retained positions cover the gap. Otherwise choose a long distance,
pack from either end toward it, and cap each other distance at three.
The chosen distance still has two spare positions. Equalities and the
availability of two distinct results are preserved. For fixed arguments,
check anchors and up to two interior values per result gap. All supported
predicates are constant inside each gap. Boolean slots use both values.

Concrete valuation witnesses can be shortened by moving nonliteral
integers together within one gap, preserving order and equality and
keeping Boolean values separate. A witness for **absence** of a result
retains its original spacing. No general theorem prover is invoked.

## Can an ensures guard hide a bad result?

For one persistent function in a checked snapshot, inspect every lazy
`&&` and `||` in its postconditions. Use an absolute compiler path in
`SPX` and a private scratch directory in `TMPDIR`.

```sh
python3 -IB scripts/graph_review/guard_reach.py --compiler "$SPX" \
  --source "$SOURCE" --function demo.copy
"$SPX" interpret "$SOURCE" --function demo.copy --arg 7
```

In `copy(x: i64) -> i64` with `requires x >= 0`, the clause
`ensures x >= 0 || result == x` skips the equality on every admitted
input. A body returning `0` succeeds for `7`. Changing the guard to
`x < 0` makes the equality live and the same call fails its postcondition.
Returning `x` then yields `7` with the equality still live.

The `semaprax.guard-reach.v1` report lists right operands in operator
preorder by zero-based `ensures` index and graph field `path`. It distinguishes
`empty_domain`, `blocked_by_earlier_ensures`, `blocked_by_parent` and
`guard_dead` (the operator runs but always skips its right side). A `live`
witness gives positional arguments and a candidate result reaching the
operand. It may fail that clause or differ from the actual body result.
The same scalar order cells and eight-million-unit valuation cap apply.
Exit 0 means analysis completed. Unsupported clauses and budget overruns
exit 1 without a report.

### Does the operand affect acceptance?

Append `--influence` to the guard command for `semaprax.guard-reach.v2`.
Each row retains its ordinary reachability status. Its `influence` is
`skipped` if the operand never runs, `masked` if it runs but flipping
its Boolean answer never changes acceptance, or `influential` if a
single flip can change the verdict. The last case includes an
`influence_witness` with `args`, candidate `result`, and Boolean `before`
and `after` verdicts for the **entire** postcondition list.

For example, in `((false || result == x) || true) && result >= 0`,
the equality runs but the fallback `true` masks its answer. The final
comparison can still reject a negative result. Influence alone cannot
establish that a contract expresses the intended behavior or that the
body ever produces the witness.

Each replay flips one occurrence after evaluating its right operand,
then follows the resulting lazy path through the remaining clauses.
Only ordinary evaluations count toward reachability. Flips add no new
comparison boundaries, so the same order cells suffice. Before exploring
them the tool charges the original bound times one plus the number of
lazy operands, still capped at eight million units.

### Which inputs reach a requires operand?

Use `--requires` on its own for `semaprax.guard-reach.v3`. This mode
includes single-flip influence. It visits all candidate input cells in
the same bounded scalar order profile, including rejected inputs. It
evaluates preconditions in source order and stops at the first false
clause. The `domain` field describes whether **any** input is admitted.
Even an empty domain can have live, influential operands.

```sh
python3 -IB scripts/graph_review/guard_reach.py --compiler "$SPX" \
  --source "$SOURCE" --function demo.copy --requires
```

For example, give `demo.copy` the precondition
`requires x >= 0 || x == 1`. Every negative input reaches the equality
and fails it. Flipping that answer admits the input. Adding a second
clause `requires x >= 0` leaves reachability unchanged but masks the
equality because the second clause rejects every such input.

Each row gives a zero-based `requires` index and a right operand path.
A `live` row has a positional `args` witness and a `reach_domain` of
`admitted_only`, `rejected_only` or `both` across ordinary evaluations.
Skipped operands distinguish `blocked_by_earlier_requires`,
`blocked_by_parent` and `guard_dead`. An `influential` row gives
`influence_witness.args` and the whole admission verdicts `before` and
`after`. No candidate result participates. A replay can expose a later
operand without making that operand live in the original preconditions.

Both clause lists must pass the same checks. Before the first input the
tool charges the complete strength bound, including its result allowance,
times one plus the number of lazy precondition operands. This evidence
concerns the stated input relation only. It establishes neither body
correctness nor the intended admission policy. Run the offline controls
with the following command. Set `SPX` to an absolute compiler path to
include the checked example and the earlier postcondition controls.

```sh
python3 -IB -m unittest discover -s scripts/graph_review -p test_guard_reach.py
```

## Receipt and resource limits

`semaprax.module-contract-review.v1` binds exact source and graph hashes,
compiler and analysis code, revision IDs, policy, budget, module metadata
and all rows. Compare replay against the full canonical UTF-8 bytes
including LF. A compact response is a view, never a replay input.

`semaprax.compact-module-contract-review.v1` carries the full receipt
digest, verdict, unique-result policy and module incompleteness.
Each row has these fixed positions.

```text
[id, kind, status, breaks, incomplete, changed_signatures_or_null,
 effects_added, effects_removed, comparison_or_null, before_strength, after_strength]
comparison = [status, reason_or_null, witnesses]
strength   = [status, ambiguous, decisive_witnesses, requires, ensures]
clause     = [status, witness_or_null]
```

Clause position is the zero-based index. Decisive strength witnesses
include ambiguity and empty results. Positive domain and feasibility
examples stay in the full receipt. Absent sides use `null`. A before
assessment exactly equal to the after assessment uses `"="`. Unsupported
or unexamined assessments contain just status and reason. Changed
signatures are a before/after pair.

Limits are 1 MiB per source, 16 MiB per graph, 256 IDs in the union,
32 clauses per phase, 256 expression nodes per model, and 4 MiB per
receipt. Each valuation operation can charge up to eight million work
units. The module reserves this much before each operation and charges
the computed upper bound against 32 million total. A missing reservation
leaves that analysis unexamined. `--max-bytes` includes LF and never
truncates the output.
