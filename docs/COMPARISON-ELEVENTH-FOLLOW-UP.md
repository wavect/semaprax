# Cross-project follow-up XI

Status: Follow-up study of selected workloads.

Audience: Compiler contributors and benchmark maintainers.

The [previous comparison](COMPARISON-TENTH-FOLLOW-UP.md) found a
three-way contract failure in the interpreter. This run asks whether the
same testing technique helps when every proposed input also requires
native and Wasm builds. Three other changes address which bytes enter
a Wasm proof, when the editor can recover an incomplete call and how a
program can construct UTF-8 bytes.

## Checking the same arguments on three backends · #2736–#2738

The [provider](../benchmarks/cross-language-v1/intent/triple-provider.spx)
promises to return its first argument. It adds one only at
`(99, true, true)`. The admissible product contains 404 tuples. Neither
compiler-guided search returned a witness. With four candidate calls
and one independent precondition control per run, the
[backend matrix](../scripts/verification_audit/MATRIX.md#exercise-higher-order-interactions)
produced the following results.

| Selection | Agreed returns | Agreed postcondition failures | Rejected control | Decision |
| --- | ---: | ---: | ---: | --- |
| Ordinary | 4 | 0 | 1 | Incomplete |
| Strength three | 3 | 1 | 1 | Agreed failure |

The third strength-three call hit the fault. All three backends rejected
`(-1, false, false)` at entry. The five calls used the same target and
source in each run, with a fresh wrapper per argument tuple.

| Boundary size | Distinct assignments | Planned | Covered by agreed returns |
| --- | ---: | ---: | ---: |
| Single | 8 | 8 | 7 |
| Pair | 20 | 10 | 8 |
| Triple | 16 | 4 | 3 |

The [regression](../scripts/verification_audit/test_matrix.py) replays the
full report before returning a brief result. Changing strength from three
to four invalidates replay even though arity limits both to triples.
Increasing the recorded coverage count also invalidates replay. This
fixture demonstrates a difference in fault detection at one fixed budget.
It gives no estimate of the relative frequency of faults across projects.

## Complete Wasm bytes in the theorem · #2730–#2731

The [Lean decoder](../proofs/wasm-select/Module.lean) connects a complete
emitted file to the selector's typed export, reachable functions and
modeled stack execution. For five files the theorem establishes equality
with the reified graph and restoration of depth to zero for every pair
of 64-bit arguments and every initial 32-bit depth.

The [v1 replay](https://github.com/wavect/semaprax/blob/ef1efe474be983baead524056108adc2a44c31fd/proofs/wasm-select/MODULE.md) checked 64 input pairs per
file in Node, rejected 16 malformed variants per file and distinguished
a valid altered comparison in each case. An exact second run reproduced
the [v1 receipt](https://github.com/wavect/semaprax/blob/ef1efe474be983baead524056108adc2a44c31fd/proofs/wasm-select/module.json). A changed observation
count was refused. In that run Lean framed the unreachable private entry
and Node validated its instructions. The [v2 replay](../proofs/wasm-select/MODULE.md#private-entry)
also checks that entry in Lean. Graph translation and the specified runtime
model remain trusted. General production compiler correctness is open
in [#2528](https://github.com/wavect/semaprax/issues/2528).

## Help while typing a project call · #2732–#2733

An unfinished nested call such as `add(1, subtract(6, ` can now yield
the active parameter and the example insertion `0))`. The
[project adapter](EDITOR-PROJECT-LSP.md#missing-scalar-arguments)
rechecks the proposed buffer alongside every unsaved member, verifies
the resolved target and inserted argument positions, then checks for
disk or buffer drift. The client decides whether to apply the edit.
A type-correct placeholder can still violate a runtime precondition.
The focused suite covered 30 argument, completion, signature and rename
tests, including refusals and navigation after an edit.

## Building UTF-8 from scalar values · #2734–#2735

The [Unicode example](../examples/unicode-cursor-project/README.md)
now gives a scalar's encoded width and individual bytes without
allocation. The interpreter and native executable checked 25 signed
inputs. The generated web binding checked 3,155 distinct unsigned inputs,
including all 2,048 surrogate code points. For 1,105 valid scalars it
matched the host encoder and decoded the bytes back to the original
scalar. The example distinguishes an invalid scalar from an invalid
byte index. These APIs belong to the example project.
