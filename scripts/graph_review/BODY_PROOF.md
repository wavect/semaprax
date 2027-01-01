# Static body checks for scalar functions

[prove_body.py](prove_body.py) checks whether each admitted input can
execute the body safely and satisfy every declared postcondition. Supply
a trusted reference to check whether the specification changed as well.
This is opt-in local analysis. Compiler admission and backend code
generation are unchanged.

For binary64 arithmetic, use the separate
[compiler contract checker](VERIFY-CONTRACTS.md#verify-binary64-contracts).

## Run

Use the trusted project checkout and a private Python environment with
`z3-solver==5.5.0.0`. The measured configuration used CPython 3.13.13
and the library bundled with the wheel. The solver is optional for the
rest of SEMAPRAX. This command installs nothing and needs no network.
Run from the repository root, with absolute paths and private scratch
space on the SSD.

```sh
D=scripts/graph_review
"$PYTHON" -I -B "$D/prove_body.py" --compiler "$SPX" --scratch "$TMPDIR" \
  --source "$AFTER" --baseline "$BEFORE" > "$TMPDIR/body.json"
"$PYTHON" -I -B "$D/prove_body.py" --compiler "$SPX" --scratch "$TMPDIR" \
  --source "$AFTER" --baseline "$BEFORE" --verify "$TMPDIR/body.json" \
  --compact --max-bytes 4096
```

Omit `--baseline` on both runs for a body-only check. Review the exit
code even when a command produced a receipt.

| Exit | Decision |
| --- | --- |
| 0 | All function rows proved, with compatible reference contracts if requested. |
| 2 | Refusal, including invalid source or CLI, unsupported module inventory, failed replay, changed tools, stale evidence or insufficient output space. No partial receipt. |
| 3 | At least one counterexample reproduced or a reference comparison reported a break. Other rows may still be open. |
| 4 | Incomplete, with no established break. |

A `proved` body under `ensures true` establishes no useful constraint on
its result. The command cannot infer intent. Select a reference independently.
The [comparison](AGAINST.md) additionally checks lost inputs, newly
permitted results, interfaces and effects. Its logical fragment is narrower
than the body check. Arithmetic involving parameters can leave a baseline
comparison incomplete even if the body alone passes.
For one pure scalar declaration, [check arithmetic refinement](REFINEMENT.md)
to compare permitted results independently of both implementations.

## Reading the obligations

Each source is checked as an independent snapshot. The command enumerates
all checked persistent function IDs in lexical order, including helpers
unreachable from `main`. For each function, read the obligations in order.

1. Each `requires` expression must evaluate safely when previous requirements
   hold. A false requirement excludes the input.
2. The `domain` row needs at least one admitted input. Its arguments are
   a satisfiability witness. Impossible premises cannot earn a passing verdict.
3. The `body` row checks for arithmetic and conversion failures over all admitted inputs.
4. Each `ensures` expression must evaluate safely and hold with the actual
   symbolic result. A function without a guarantee stays incomplete.

The checker searches for a violation using quantifier-free bit-vector
and Boolean formulas. A trusted solver's unsatisfiable answer discharges
a search for a counterexample. An unanswered query is incomplete. A refutation
or uncertainty blocks dependent rows. An unsupported translation marks
that function's rows incomplete. The checker does not discard other
functions because one failed.

Before creating a solver, the checker validates that every conjunct is
Boolean and belongs to the main Z3 context. It can then discharge a search
that includes literal false, the negation of literal true, the exact term
`Not(And(True, True))`, or the direct negation of equality between structurally
identical Boolean or 64-bit bit-vector terms. The equality check uses `z3.eq`
on the two lowered operands. On its own, an equality such as `x == x + 0` still
needs the ordinary bounded solver. The two-literal rule handles safety conditions for
simple blocks and comparisons. A nested conjunction, a different arity or
even one nonliteral child leaves that query with the solver unless a separate
rule discharges it.

For a final `Not(P)` the checker also looks for an earlier Boolean conjunct
structurally identical to `P`. It performs at most 32 `z3.eq` comparisons
after the existing checks. The largest ordinary query has 33 conjuncts,
two per clause for up to eight requirements and eight guarantees plus
body safety. Longer queries skip this rule. It never searches inside
conjuncts, reorders terms or simplifies them. A contradiction in the
domain still yields an incomplete proof with impossible preconditions.

[Solver controls](test_solver_shortcut.py) compare complete ordered proofs
and count fresh solver constructions. For an identity body requiring
`x == 7` and guaranteeing `result == 7`, the expected counts are five
without shortcuts, two with the earlier rules and one with premise
matching. That last call supplies the domain witness. Changing the
guarantee to `result == 8` still takes two calls with either shortcut
set. These counts imply no timing result.

Evaluation safety remains a separate obligation. For example, `0 / x` and
`0` have identical lowered values, but evaluating the division still fails
when `x` is zero. Domain witnesses, counterexamples and their independent
replay follow the same checks as before. No solver state is reused.

[Lowering](body_terms.py) uses signed 64-bit values. When adding or
subtracting a constant right operand, it computes the signed offset in
mathematical integers. For a positive offset d the left operand must be
at most MAX − d. For a negative offset it must be at least MIN − d.
This includes subtraction of MIN, which requires a negative left operand.
Both sides must evaluate safely, even for an offset of zero. Other
additions, subtractions and multiplications use sign extension to 128
bits to detect overflow.
Division truncates toward zero and remainder follows the dividend. Both
reject zero divisors and minimum signed integer divided by −1. Negation
of the minimum fails. Blocks include safety of every initializer, even
unused ones. Only the selected branch or required Boolean operand contributes
its safety condition. Binding lookup uses resolved IDs.

For a constant dividend of 1 or −1, a divisor of 1 preserves the dividend
and a divisor of −1 negates it. The remainder is zero in both cases.
Every other nonzero signed divisor gives a zero quotient and leaves the
dividend as the remainder. The symbolic formula uses these comparisons
and keeps the original safety checks on both operands and the operator.
This lets the [recursive uniqueness check](test_recursive_unique.py)
exclude an unsafe proposal within the usual solver budget. The companion
case actually reaches division by zero and replays the fault.

When the lowered operands of division or remainder are structurally
identical Z3 terms, the value on every defined input is 1 or 0 respectively.
The scalar lowering uses these constants while retaining both evaluation
conditions and the checks for zero and signed overflow. For example, an
unused initializer in just one operand can still fail before the operator.
Term identity is a structural check and requires no solver query. This
simplification affects only local proof formulas.

## Independent replay

For each refutation the command runs the original source through
[ordinary interpretation](../../docs/INTERPRETER-V1.md), checking the
source, revision, function, typed arguments, envelope and failure class.
The detailed trace command requires a zero-argument `i64` root. A second
private copy adds that caller with the same arguments. A Boolean result is
converted to 0 or 1 only in the caller. The target's checked graph must
remain identical. The trace must bind the second source and revision,
reproduce the status and report exactly the completed prefix, with no
dropped events. False clauses fail, interrupted ones abort. A body fault
has no clause ID. Any disagreement refuses the report.

## Checked bitwise arithmetic

Without `--baseline`, the body command accepts the exact compiler
identities of the [seven signed word operations](../../docs/NUMERIC-FUNCTIONS-V1.md#bit-operators).
It also admits [signed minimum, maximum and checked magnitude](VERIFY-CONTRACTS.md#scalar-word-helpers).
Complement and magnitude take one by-value `i64` and the others take two. All reached
operands must evaluate safely. A declaration using a builtin identity
makes the graph ambiguous and is refused. Baselines and edit sessions
keep their existing admission rules.

Shift counts must lie in 0 through 63. Independent graph evaluation
identifies which reached operation failed. A bad count reports
`conversion` with `semaprax.convert.v1` code 1. An operand overflow
reports `arithmetic` even if the count would be invalid. The interpreter
and its clause trace must reproduce the selected failure. The [live
tests](test_prove_live.py) cover all three phases and lazy evaluation.
For paired comparisons, use [refinement with `--bitwise`](REFINEMENT.md#compare-bitwise-results).

The checker models all 64 bits. AND with a nonnegative operand bounds the
result between zero and that operand's upper bound. OR and XOR of two
nonnegative operands preserve their maximum bit width. For addition,
subtraction and multiplication, integer endpoint bounds discharge a
local overflow check only when the entire interval fits. Otherwise the
existing checked arithmetic obligations remain. No bound removes an
operand's evaluation conditions.

[The live regression](test_prove_live.py) extracts the exact
[standard multiply-add](../../std/num-overflow/src/overflow.spx)
into an executable module and checks its range contract and body safety.
It binds a second graph to the same digest, then separately asks whether
any result can differ from zero-extending a 32-bit multiply-add. The
second obligation checks the mathematical meaning beyond the declared
range. It belongs to this test, so the CLI alone does not establish
that stronger specification. A negative case replays overflow in
`i64_bit_and(x + 1, 0)` with `x = 9223372036854775807`.

## Limits and trust

The profile admits pure value expressions over `i64` and `bool`,
comparisons, lazy operators, checked arithmetic, immutable local
bindings and conditionals. It excludes loops, user calls, mutation,
ownership transfers, effect handlers, floating point and aggregate types.

- At most 1 MiB per source, 16 MiB per graph, 32 functions and 128 total
  obligations per module. Each function has up to four parameters, eight
  requirements, eight guarantees, 64 bindings, 512 expression visits
  and nesting depth 80 counting the root at zero.
- Each query has a 1,000 ms timeout and 100,000 Z3 resource units. Timeout
  and solver resource limits can make results machine-dependent.
- Full reports are bounded at 4 MiB. `--max-bytes` covers the complete
  selected JSON and newline. Compact output retains all obligation rows
  as `[phase, index, status, reason, args]` under `[id, status, rows]`.
  Use the full receipt for traces and replay. A compact receipt cannot
  serve as verification input.

Trust the compiler graph and interpreter, Python environment, verifier,
solver and local filesystem. The receipt binds tool and source hashes.
These detect persistent drift, without authenticating the publisher or
preventing a substitution followed by restoration. Exact replay runs
the analysis again. A solver change, timeout or different witness can
invalidate a receipt. No independently checked proof certificate, native
code guarantee, Wasm guard coverage or deployment authority is produced.
See the [threat model](THREAT_MODEL.md) and [paired study](../../docs/VERA-BODY-REVIEW.md).
