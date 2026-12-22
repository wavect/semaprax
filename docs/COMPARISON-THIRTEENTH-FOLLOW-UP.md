# Cross-project follow-up XIII

Status: Follow-up study of selected workloads.

Audience: Compiler contributors and benchmark maintainers.

The [previous comparison](COMPARISON-TWELFTH-FOLLOW-UP.md) checked private
Wasm calls at four starting depths. It treated a taken guard as an absent
result. An operator needs to distinguish an actual call to the failure
handler from invalid input to the validator. A reviewer also needs to
know whether separate backend proofs describe the same program.

## What happens at a depth limit? · #2777 and #2778

In the [new frame semantics](../proofs/wasm-select/MODULE.md#private-entry),
a caller at unsigned depth 255 enters successfully. Its helper increments
the global to 257 and calls import 6 with code 18. At depth 256 the caller
itself makes the same call. At 4,294,967,295 the first increment wraps to
zero. Both frames return successfully and restore the original global.

Lean proves this split over the entire i32 domain in the model. The real
export resets depth before use. To observe the private path, Node ran
copies with two extra exports. Across five programs, three code variants,
eleven starting depths and two callback behaviors, **330 calls** agreed
with the expected values, callback counts and global depths. When the host
returned from the failure import, Wasm trapped. When it threw, the host
exception escaped. The Lean event records the call and depth. Distinguishing
those host behaviors belongs to the execution test.

## Did the compiler emit the intended program? · #2779 and #2780

The [translation validator](../proofs/wasm-select/Translation.lean)
starts from an independently specified graph grammar. Structural induction
connects all six comparison operators and arbitrarily nested selections
to the existing byte encoder and stack semantics. The theorem requires
the entire module to pass extraction and its wrapper and helper to match
the reference lowering exactly. The [source projection](../proofs/wasm-select/Source.lean)
also requires the same graph and entry arguments to reproduce the original
source bytes.

The [five-module run](../proofs/wasm-select/module.json) checked 25
module theorems and refused 135 malformed module controls. A second build
reproduced the 67,985-byte receipt. Three private-entry tests passed.
A renamed module still passed graph-only validation. With source binding
enabled, Lean rejected that same input because the fixed module name
had changed. A modified receipt failed with no partial output.

## Do both production artifacts agree? · #2781

The [joint replay](../proofs/darwin-select/JOINT.md) links fresh arm64
probes and rebuilds the corresponding Core Wasm files. Each of five Lean
theorems includes the original bytes, one graph, the extracted instruction
words and the complete Wasm file. For every pair of i64 inputs, the two
modeled returns have the same value. The native harness also ran 320
concrete calls. A missing return, a different program's Wasm and a source
newline change are separate rejection controls.
Two focused harness tests passed, including injection of an unexpected
axiom and an axiom belonging to another case. A second fresh build
reproduced the 13,362-byte joint receipt. All five source, graph,
expression and module hashes agreed with the separately replayed corpus.

These checks used a direct build of the CLI, an existing private emitter
helper whose graph must match the CLI, Clang, Node and Lean 4.34.0. They
cover the fixed pure-selector grammar and the observed artifact profiles.
Memory, ownership, cleanup, effectful commands and the complete set of
production targets remain outside the theorems. Mach-O extraction, the
instruction and ABI models, trusted tooling and the recorded proof axioms
remain assumptions. [Issue #2528](https://github.com/wavect/semaprax/issues/2528)
tracks the broader compiler claim.
