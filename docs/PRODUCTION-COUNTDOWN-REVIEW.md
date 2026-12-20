# From generic contracts to linked countdown programs

Status: Compiler review.

Audience: contributors working on recursion and backend equivalence.

[Vera IV](VERA-INDUCTION-REVIEW.md) found a program whose mathematical
recursion terminates even though the interpreter can run out of frames.
That boundary makes a useful test of compiler behavior. A backend can
compute the right integer on every successful example and still check
depth too late, lose the failure token, or publish a result on failure.

This study asks two independent questions. Can a reviewer check a generic
function before anyone calls it? When a recursive call does have concrete
machine code, which behaviors can a reviewer establish from those bytes?

## Checking a promise before specialization

[Template verification](../scripts/graph_review/TEMPLATES.md) reads
checked `function_template` nodes. For two inputs of one opaque type it
needs only two cases, equal and unequal. For four inputs of the same type
there are 15 partitions. The checker enumerates them in first-occurrence
order, independently per type owner, and takes the product with Boolean
arguments. Pure selection, immutable binding, equality and Boolean logic
preserve this abstraction by structural induction. The evaluator visits
both branches to reject unsupported syntax even on an unreachable arm.
The supported operations are pure and total.

The [good example](../benchmarks/cross-language-v1/vera/calls/generic_good.spx)
and [bad example](../benchmarks/cross-language-v1/vera/calls/generic_bad.spx)
have the same abstract question with or without callers. The
[focused tests](../scripts/graph_review/test_parametric.py) strip the
callers to obtain v14 graphs, then check the original v34 graphs against
the concrete `bool` and `i64` proofs. In the bad case the partition
distinguishes the two argument classes. Concrete interpreter wrappers
independently reproduce an `ensures` failure for each specialization.

An abstract witness makes no claim that every type realizes the partition.
Empty preconditions, missing guarantees, unsupported operations and exhausted
budgets produce incomplete results. This argument assumes a nonempty
domain with ordinary equivalence equality. It does not cover effects,
ownership, arbitrary data constructors, overloaded operations or layout.

## Checking instructions after linking

The [reproduction guide](../proofs/darwin-countdown/README.md) defines
the accepted source bytes, host assumptions, call contracts and refusal
rules. The [capture](../proofs/darwin-countdown/study.json) separates the
source proof, linked instruction checks and observations for each program.
Every case builds with the normal SEMAPRAX native driver. No experimental
assembler or Rattle runtime participates.

| Input to `down` | Interpreter | Native outcome | Reason |
| --- | --- | --- | --- |
| 1, 3, 17 | Returned zero | Printed zero and exited 0 | All helper frames admitted |
| 254 | Returned zero | Printed zero and exited 0 | Last admitted frame runs the base case |
| 255 | Depth exceeded | Reported 256 frames and exited 73 | Ceiling precedes the base case |
| 300 | Depth exceeded | Reported 256 frames and exited 73 | Ceiling reached before zero |

At entry `main` already occupies one frame. A successful countdown uses
`x + 1` additional frames. At any entry depth `d` success for nonnegative
`x` therefore requires `x + d < 256`. The
[Lean proof](../proofs/darwin-countdown/Countdown.lean) establishes this
condition for the mathematical frame relation. The
[linked validator](../proofs/darwin-countdown/machine.py) checks five
helper cases covering all signed 64-bit arguments at depths 1 through 256
and one entry path per binary. It verifies the recursive decrement,
child capacity, stack and register restoration, status propagation,
output publication and output arguments under explicit assumptions.
The six concrete observations exercise only positive entry inputs.

The [mutation suite](../proofs/darwin-countdown/test_machine.py) changes
20 reached instruction words individually, including a comparison of the
stack guard with itself, a changed import jump and a wrong failure exit.
Two further controls corrupt a constant and remove import metadata.
The validator must reject every change. The tests never execute these
variants. The [reader](../proofs/darwin-countdown/macho.py) and
[decoder](../proofs/darwin-countdown/decode.py) have separate checks.

### What the evidence can establish

The [A64 instruction reference](https://developer.arm.com/documentation/ddi0602/latest),
[procedure call standard](https://github.com/ARM-software/abi-aa/blob/main/aapcs64/aapcs64.rst)
and [Apple platform conventions](https://developer.apple.com/documentation/xcode/writing-arm64-code-for-apple-platforms)
guide a small hand-written model. The proof trusts that implementation
and the solver. Lean checks the recurrence independently. It does not
verify the Python correspondence, the entire ISA, the runtime or the
compiler. A different program, target, toolchain layout or resource regime
requires its own evidence. The linked observations are local to one host.

Reviewers can use an abstract model to find a generic mistake before any
instantiation, a concrete replay to reproduce it, and a linked validation
to check selected production output. The three claims have distinct
inputs and trust boundaries. This trial does not measure relative speed,
token cost or proof coverage across entire languages.

## OPT work

| Issue | Scope |
| --- | --- |
| [#1619](https://github.com/wavect/semaprax/issues/1619) | Bind proofs to the actual Darwin arm64 image |
| [#1621](https://github.com/wavect/semaprax/issues/1621) | Check call boundaries and constant addresses in linked production images |
| [#1617](https://github.com/wavect/semaprax/issues/1617) | Decode the linked A64 instructions used by recursive countdown |
| [#1624](https://github.com/wavect/semaprax/issues/1624) | Execute linked recursive frames with checked memory and register state |
| [#1626](https://github.com/wavect/semaprax/issues/1626) | Prove recursive descent and returned results at the native ABI |
| [#1625](https://github.com/wavect/semaprax/issues/1625) | Check negative inputs and depth exhaustion in the linked helper |
| [#1623](https://github.com/wavect/semaprax/issues/1623) | Prove the production entry to output path |
| [#1627](https://github.com/wavect/semaprax/issues/1627) | Check the induction behind the production recursion bound in Lean |
| [#1628](https://github.com/wavect/semaprax/issues/1628) | Reject corrupted machine-code evidence with semantic controls |
| [#1629](https://github.com/wavect/semaprax/issues/1629) | Regenerate source-to-image evidence through the production compiler |
| [#1630](https://github.com/wavect/semaprax/issues/1630) | Compare production machine proofs and live executions at the boundary |
| [#1620](https://github.com/wavect/semaprax/issues/1620) | Prove generic equality bodies before specialization |
| [#1618](https://github.com/wavect/semaprax/issues/1618) | Explain generic countermodels without inventing a concrete type |
| [#1622](https://github.com/wavect/semaprax/issues/1622) | Bind generic proofs to checked source and concrete observations |
| [#1631](https://github.com/wavect/semaprax/issues/1631) | Publish a production and parametric proof coverage map |
