# Cross-project follow-up XXIII

Status: Follow-up study of selected workloads.

Audience: Compiler contributors and benchmark maintainers.

A syntactic call rank excludes mutual recursion and even an unvisited
recursive branch. The [resource theorem](COMPARISON-TWENTY-SECOND-FOLLOW-UP.md)
established file construction for such programs but could only derive
matching execution automatically for ranked entries.

## Following the executed path

[`recursiveProgram`](../proofs/kernel-stack/total/Recursive.lean) takes
admission, sufficient writer resources and a completed source evaluation.
It derives successful serialization, exact decoding, a source reduction
and eventual file behavior for every incoming depth. There are two
possible conclusions. Either the file matches the source result or its
guard stopped execution at depth 257 with the depth-limit event.
No target run is a premise of this first theorem.

`recursiveMatches` additionally takes one completed run of the projected
bytes in the Lean machine at initial depth zero and excludes the limit
observation. Fuel monotonicity and the export's depth reset make that
observation valid at every larger fuel and every incoming depth.
The proof derives the result agreement. The CLI separately checks the
production bytes, the original source projection, graph and Node trace.

## Evidence

All four accepted cyclic tables have no function-rank witness. Each
[receipt](../proofs/kernel-stack/codec/recursive) includes 177 audited
declarations, with at most `propext`, `Classical.choice` and `Quot.sound`.

| Input | Observation | Imported calls | Final depth |
| --- | --- | ---: | ---: |
| [Countdown](../proofs/kernel-stack/cases/countdown.spx) | 21 | 12 | 0 |
| [Mutual recursion](../proofs/kernel-stack/codec/recursive/mutual.spx) | 15 | 6 | 0 |
| [Skipped self-call](../proofs/kernel-stack/codec/recursive/shortcircuit.spx) | 42 | 0 | 0 |
| [First fault](../proofs/kernel-stack/codec/recursive/firstfault.spx) | Division by zero, code 4 | 3 | 4 |

In the last case the two subtractions precede the failed division. No
remainder import runs while the error propagates. The
[unconditional loop](../proofs/kernel-stack/codec/recursive/diverge.spx)
reaches the runtime depth guard. Its result is outside the arithmetic
profile, so the verifier releases neither a receipt nor a module.

The [boundary proof](../proofs/kernel-stack/total/DepthControl.lean)
starts at the internal prologue because the public export resets depth.
For any image, stack, locals and prior history, entry at depth 255 reaches
256. Entry at 256 appends the depth-limit event and stops at 257. A
separate direct call checks successful depth restoration, sticky failure
before a trap, and exhaustion of simulation fuel.

## How to reproduce

The [verifier instructions](../proofs/kernel-stack/codec/README.md)
cover both modes. The default still requires a rank. The opt-in
`--finite` mode checks one completed source execution with a budget
of 256 for the source derivation and the modeled run. It separately
checks structural writer fuel 256. The method is conservative. A deeper
finite call or large expression may exceed a checker budget.

All six focused verifier tests passed. The four cyclic receipts reproduced
exactly and released bytes matching their recorded module digests. Both
modes agreed on the acyclic case returning 128. A receipt from the other
mode, a stale receipt, divergent execution and an altered artifact all
failed with empty stdout. The separate default rank refusal still held.

This closes #2847–#2849 for the scalar profile. It establishes no general
termination result for recursive programs, no external engine conformance
and no refinement of arbitrary Rust or native compiler paths (#2528).
