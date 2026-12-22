# Cross-project follow-up XIX

Status: Follow-up study of selected workloads.

Audience: Compiler contributors and benchmark maintainers.

[The previous interpreter](COMPARISON-EIGHTEENTH-FOLLOW-UP.md)
established a match on each tested invocation. A trace alone cannot
answer two questions. Does the code in a skipped branch also implement
its source expression? Can a depth exception occur even though an
observed execution returned normally?

## The branch the runtime never sees · #2814–#2818

The [mixed example](../proofs/kernel-stack/cases/mixed.spx) returns
42. Its other arm contains 77. The [regression test](../proofs/kernel-stack/test_replay.py)
recompiles the source with 78 instead. Exactly one Wasm byte changes.
The public result, import history and final global are identical.

In the negative check we give Lean the original expression and the
second module. The decoded execution still agrees with the trace.
The structural check fails. The test deliberately omits the reference
encoder and source renderer, so neither of those equalities can cause
this rejection.

The [simulation proof](../proofs/kernel-stack/core/SIMULATION.md)
works for arbitrary related tables and finite evaluations, including
recursive evaluations. The relation requires the instructions for
both branches, every argument, all local bindings and each callee.
At runtime only the selected branch executes. A failed argument stops
evaluation before any remaining arguments or the call itself.

The first result allows an exception at the actual ABI depth guard.
An independent execution checks each concrete certificate. A second
result rules out that exception before measuring the program when its
call graph has a small enough decreasing rank.

## When the guard cannot fire · #2819–#2821

A leaf has rank zero. A caller must have a strictly greater rank than
each of its callees. The [rank generator](../proofs/kernel-stack/core/ranks.py)
proposes numbers. [Lean](../proofs/kernel-stack/core/Budget.lean) checks
the edges derived from the source expressions, including nested
arguments and lazy operands. The entry must have rank at most 255
because its own frame counts. The reset wrapper consumes no frame.

The [lazy example](../proofs/kernel-stack/cases/lazy.spx) calls
`danger(0)` behind both a false conjunction and a true disjunction.
Neither call runs. Assigning rank zero to both functions still fails
the source check. A self-call likewise prevents a decreasing rank even
when a particular invocation terminates.

[The ranked theorem](../proofs/kernel-stack/core/Ranked.lean) uses
that check to rule out the depth alternative. It combines a safety
invariant with the separate existence proof for decoded execution.
The interpreter running out of fuel could satisfy the safety invariant
alone. It cannot satisfy the combined conclusion.

## Scope of the evidence

The [version 3 receipt](https://github.com/wavect/semaprax/blob/180ab1bcebed2110617ebd60d9aaadcc241934c4/proofs/kernel-stack/receipt.json) records the verified
source and module digests, runtime observations and proof inventory.
All 18 modules (37 source functions) passed structural checking. All
17 acyclic modules also passed the ranked proof. The axiom audit
covered 254 declarations. The 36 import events, ten return values
and eight arithmetic failures agree with the previous receipt.

Each module also undergoes two independent guard changes. One replaces
the unsigned comparison with a signed comparison. The other changes
the threshold from 256 to 257 while preserving the original opcode and
the length of its canonical immediate. Both must fail decoding.

The 21 focused tests include a separate three-frame arithmetic fault.
The outer call subtracts one from one. The inner call divides seven by
the resulting zero. The checked observation retains the subtraction,
the throwing division and final depth three. The pending addition
never runs. The same test checks conservative entry ranks of 255 and
256 and rejects a missing, surplus or inconsistent rank.

The [countdown](../proofs/kernel-stack/cases/countdown.spx) has a real
recursive edge. Its structural certificate and observed execution are
checked separately from the decreasing-rank result.

[Issue #2528](https://github.com/wavect/semaprax/issues/2528) remains
open. These results establish a theorem about related scalar tables
and a testable way to discharge its premises for emitted files.
They do not prove that the production compiler always establishes the
relation. Parser and graph refinement, the runtime implementation,
memory, ownership, effects and native target correctness still require
separate evidence.
