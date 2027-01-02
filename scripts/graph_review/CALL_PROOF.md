# Which call broke the contract?

[prove_calls.py](prove_calls.py) checks all explicit functions and concrete
generic instances in one compiler-checked module. Use it when a caller
depends on another function keeping its promise. For contract changes
between revisions through helper calls, use [refinement with calls](REFINEMENT.md#follow-helper-calls).
For an inventory of individual body proofs without call expansion, see
[body comparison](BODY_PROOF.md).

Use a trusted compiler, repository and private Python environment. The
[study](../../docs/VERA-CALL-REVIEW.md) used CPython 3.13.13 with
`z3-solver==5.5.0.0`. Set `PYTHON` and `SPX` to absolute executable paths
and `TMPDIR` to an existing private directory. No installation or network
lookup happens in this command.

```sh
D=scripts/graph_review
F=benchmarks/cross-language-v1/vera/calls
"$PYTHON" -I -B "$D/prove_calls.py" --compiler "$SPX" --scratch "$TMPDIR" \
  --source "$F/good.spx" > "$TMPDIR/call.json"
"$PYTHON" -I -B "$D/prove_calls.py" --compiler "$SPX" --scratch "$TMPDIR" \
  --source "$F/good.spx" --verify "$TMPDIR/call.json" --compact --max-bytes 1024
```

`--verify` regenerates the entire full receipt. A saved compact view,
an edited byte or a different solver result fails the comparison. Never
redirect output onto the source or a receipt you still need. Inspect
exit status even when a report is available.

| Exit | Meaning |
| --- | --- |
| 0 | All inventoried roots and template groups proved for this profile |
| 2 | Refusal, including invalid source or graph, stale receipt, replay mismatch, missing tool or insufficient output budget. No partial JSON |
| 3 | At least one counterexample reproduced |
| 4 | Incomplete, with no reproduced refutation |

## Read a report

Try `bad_result.spx`. The top-level body fails in `lib.keep` at its
first guarantee. The caller's own guarantee stays blocked. In contrast,
`bad_argument.spx` fails at the first requirement of `lib.keep`, whose
body and guarantee still prove for every admitted input. Declaration
results cover all their inputs, including inputs unreachable from main.
Dependencies include both branches. A witness stack includes only the
path taken by that input. `failure.sites` lists the graph expression
IDs for the edges between consecutive frames. In `repeated.spx` the
first call passes and the second fails. The ID ends with `body.tail.right`.
If an argument fails before its callee is entered, that edge is absent.
These expression IDs belong to the recorded revision.

`semaprax.call-proof.v1` binds exact source, compiler, graph, revision,
analysis files, Python executable, solver bindings and loaded solver
library. Each function has dependencies, status, ordered obligations,
and, where applicable, the template, instance key and type arguments.
The ID of a concrete row is the graph's execution identity. The template
rollup quantifies only over listed instances. A missing guarantee or
uninstantiated template leaves an incomplete result. A refutation takes
precedence over an incomplete result, which takes precedence over proof.

`semaprax.compact-call-proof.v1` stores the full receipt digest in `full`.
All references are zero-based indexes in the sorted `functions` array.
The shapes are positional.

| Row | Fields in order |
| --- | --- |
| Function | execution or declaration ID, status, dependency indexes, obligations, optional reason or null |
| Template | template ID, worst status, instance indexes |
| Obligation | phase, zero-based ordinal, status, reason, arguments or null, then optional core or replay |
| Replay | mode, stack indexes, failing phase, failing ordinal, failing clause ID or null, status domain, code, call expression IDs |

A domain row can carry one satisfying input. For an empty domain its
last field contains a core of `{index,clause}` records or null if a
subset query was inconclusive. A counterexample instead carries the
arguments to its root. Use the full report for exact tool bindings,
all clause identities and trace digests. Both projections have no
authority to change the source or admit a build.

## How the check works

1. Compile a private snapshot. Resolve each direct call by declaration
   or concrete execution ID. Validate the specialization key, template
   ownership, substituted parameter types, argument types and return type.
2. Inline each call with fresh local bindings. Combine checked argument
   evaluation, callee admission, actual body safety and every guarantee.
   Feed the actual return expression back into the caller. Lazy Boolean
   and conditional branches guard their safety conditions.
3. Check requirement evaluation safety under preceding predicates.
   A false root predicate excludes that input. A failed nested requirement
   during execution is a fault. Require a satisfiable domain, prove body
   safety, then prove guarantees in order. A failure or unknown blocks
   later obligations. For contradictory domains try deleting each
   predicate together with its safety constraint from left to right.
   Retain a deletion only if the remainder stays unsatisfiable. A completed
   pass gives an inclusion-minimal explanation. Other cores may exist.
4. Execute each failing assignment independently on the checked graph.
   Validate the selected phase, clause, stack and ordered events.
   Ordinary roots require original interpretation and a private trace
   caller (`interpreter_trace`). Concrete generic roots use an explicitly
   typed private caller (`interpreter_wrapper`). Its checked graph must
   retain the original inventory and target the exact execution ID.
   Compare the interpreter's template-level event names and instance-level
   clause identities with the expected events, including aborted clauses
   and zero dropped events. A graph-only observation cannot finish a
   refutation in this command.

## Recheck an admitted input

For an ordinary scalar call, a satisfiable domain check provides one
input. If Z3 later returns unknown on body safety or a guarantee, the
checker can substitute that input into the entire counterexample query.
All earlier assumptions must hold and the new obligation must fail.
The checker accepts only a closed Boolean and bitvector expression that
simplifies to true within the 8,192-node inspection bound. It still
requires the [usual replay](call_replay.py). An inconclusive or passing
input leaves the result incomplete. It cannot prove a universal property.
This step issues no second solver query.

## Evaluate inputs after an unknown

If body safety or a guarantee is still unknown, ordinary `i64` and `bool`
functions get one more step. It evaluates the whole counterexample query
on concrete inputs, without another solver query.

| Domain | Inputs | Possible result |
| --- | --- | --- |
| Literal bounds in the preconditions leave at most 64 inputs | All of them | Proof if every input evaluates to false, or a counterexample |
| Anything else | At most 512 combinations of 0, 1, -1 and the query's literals | A counterexample, or still unknown |

Bounds count only as top-level conjuncts of an established assumption. A
bound inside `||` is ignored. An input that does not simplify to true or
false prevents a proof. Failing candidates still need the usual replay.
`inputs_checked` on a decided obligation records how many inputs ran.

This covers `100 / parts` for `1 <= parts <= 4`, and the year 100 when
`year % 4 == 0` replaces the Gregorian rule. [The tests](test_input_search.py)
also cover the caller, a zero divisor, signed overflow and partial searches.
The [matched division and calendar rerun](../../benchmarks/cross-language-v1/ailang/proof-obligations-v1/MATRIX.md#division-and-calendar-follow-up)
recorded six proofs and three replayed refutations on the development CLI.

Generic instances, variants, affine folds, recursion and parameters of
other integer widths do not use this step. A counterexample unrelated to
the query's literals can remain unknown.

## Limits

The supported inputs are module graphs v10, v14, v15, v16 and v34, explicit
persistent declarations and acyclic, pure, by-value Boolean and signed
64-bit expressions in the [scalar subset](BODY_PROOF.md#limits-and-trust).
The v16 path admits [guarded scalar matches](VERIFY-CONTRACTS.md#guarded-scalar-matches).
On v10, v15 and v16, using [checked word operations](VERIFY-CONTRACTS.md#scalar-word-helpers)
(including signed minimum, maximum and checked magnitude) selects
`pure-bool-i64-bitwise-concrete.v1`. The interpreter must reproduce
failures in masked operands too.
Unsupported expressions and cycles stay incomplete. Invalid inventories
are refused. There are at most 32 callable and template rows combined,
128 obligations, four arguments, four type arguments, eight requirements
and eight guarantees per function. Each expansion permits 32 frames,
512 expressions and 512 bindings in total, 64 bindings per frame and
expression depth 80. The independent evaluator permits 10,000 steps.
Each solver query uses a 1,000 ms timeout and a 100,000 resource limit.
Source, graph and receipt limits are 1, 16 and 4 MiB respectively.

Trust includes the compiler graph and interpreter, the symbolic encoding,
Z3 and the local execution environment. Tool hashes help detect drift.
They cannot protect a compromised host. These checks cover no effects,
termination argument for recursion, arbitrary generic substitution,
machine-code equivalence or implicit authorization.
