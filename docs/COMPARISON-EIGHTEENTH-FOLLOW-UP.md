# Cross-project follow-up XVIII

Status: Follow-up study of selected workloads.

Audience: Compiler contributors and benchmark maintainers.

[The previous review](COMPARISON-SEVENTEENTH-FOLLOW-UP.md) checked
that the reference encoder produced the same bytes as the compiler.
It proved execution for symbolic instructions. That left a gap between
the two checks. An incorrect encoder and a correct symbolic machine
could agree on a source program while the emitted file did something
different. A runtime test could miss the difference if the final
integer happened to match.

## Can the file speak for itself? · #2809, #2810

The [decoder](../proofs/kernel-stack/core/Decode.lean) consumes the
complete file. It has no argument for a source program, emission plan
or expected return value. The [machine](../proofs/kernel-stack/core/Machine.lean)
starts at the export and follows the actual indices. It preserves
argument order, isolates function frames and branch operands, and
models local writes, signed comparisons, wrapping depth arithmetic,
typed returns and sticky faults.

The [entry case](../proofs/kernel-stack/cases/entry.spx) makes this
distinction observable. Both functions take no arguments and return an
integer. Changing the wrapper target from function 8 to 7 leaves a
valid module. Node accepts it. The Lean machine now returns 17 directly,
instead of computing 17 + 1 and returning 18. The original source
certificate fails. Two further checks retain 18 but change the depth
or reverse the operands of the successful addition. Both traces fail.

## What does the runtime observe? · #2811, #2813

The [observer](../proofs/kernel-stack/core/README.md#external-observations)
uses an unchanged web package for the public outcome. A second instance
exposes the private depth and records each import. Repeated invocations
include seven preset depths up to `0xffffffff`. Only the original bytes
are certified.

The [recursive fixture](../proofs/kernel-stack/cases/countdown.spx)
reaches the boundary with a main frame, a countdown frame and one
additional frame per decrement. The live test compares the **entire**
Node trace against the Lean executable evaluator with nesting fuel 1024.

| Peak frames | Operation at the boundary | Result | Final depth | Import events |
| ---: | --- | --- | ---: | ---: |
| 255 | Return sum through 253 | 32131 | 0 | 506 |
| 256 | Return sum through 254 | 32385 | 0 | 508 |
| 256 | Divide sum by zero | Arithmetic code 4 | 256 | 509 |
| 257 | Enter one further frame | Runtime code 1 | 257 | 511 |

The failing division keeps the depth of the throwing frame. The final
case calls the guard with tag 18 before the body can execute. These
four comparisons are executable tests. The general [guard, decrement
and reset proofs](../proofs/kernel-stack/core/Depth.lean) cover every
32-bit starting depth, including wraparound.

## What must a certificate establish? · #2812

[Verified](../proofs/kernel-stack/core/Joint.lean) requires the existing
source, lowering and byte equalities. It also requires independent
execution of the file with the observed status, depth and ordered
events. The [fuel theorem](../proofs/kernel-stack/core/Fuel.lean)
preserves every defined execution with any larger nesting budget.
Together with reset independence, each witnessed execution holds for
every incoming depth and every nesting budget at least 256.

The [version 2 receipt](https://github.com/wavect/semaprax/blob/79101f40f4a3becf6b7206ab65779b68d8a0e604/proofs/kernel-stack/receipt.json) covers
18 modules, 37 source functions and 36 observed import events.
Ten programs returned integers. The other eight cover all eight
arithmetic failure codes. Each case checks a source edit, a changed
literal or comparison in the emitted code and a signed comparison
substituted into the unsigned frame guard. The first two controls check
the byte equalities. The third must fail independent decoding.
The [focused tests](../proofs/kernel-stack/test_replay.py) add 36
malformed variants of a mixed-type module, including a bad untaken arm,
duplicate signature, invalid slot and noncanonical immediate. All 16
focused tests passed. The receipt records the axiom inventories for
161 declarations. Only `propext`, `Classical.choice` and `Quot.sound`
are permitted.

## What remains under [#2528](https://github.com/wavect/semaprax/issues/2528)

A certificate applies to the submitted source and module. The decoder
and machine model a memory-free scalar subset. The imported arithmetic
uses the shared checked arithmetic specification. The engine and the
JavaScript implementation are tested externally. General compiler
correctness still requires a proof across arbitrary supported input
programs, memory and ownership, other runtime operations and each
production target. These results establish neither an engine
conformance theorem nor a speed advantage.
