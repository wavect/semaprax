# Cross-project follow-up XXI

Status: Follow-up study of selected workloads.

Audience: Compiler contributors and benchmark maintainers.

The [previous theorem](COMPARISON-TWENTIETH-FOLLOW-UP.md) constructed
a scalar Wasm instruction image. To use it with a file, the caller
still had to show that decoding the file produced that image. This
follow-up proves that step for every successful invocation of a
complete Lean module writer.

## From a signed literal to a section · #2830–#2833

An i64 constant of −65 requires two bytes of signed LEB128, `bf 7f`.
Using only the low seven bits would produce 63. Incorrect sign
extension can leave later opcodes intact and still change a program.
The [integer proofs](../proofs/kernel-stack/codec/Immediate.lean)
cover every signed 32-bit and 64-bit value and every unsigned 32-bit
index. Each round trip preserves an arbitrary suffix. This lets the
proof compose with the next operation without treating it as padding.

[Instruction serialization](../proofs/kernel-stack/codec/Stream.lean)
uses that property inside nested branches. Each recursive read stops
at its own delimiter. The [code-section proof](../proofs/kernel-stack/codec/Closed.lean)
then recovers every body's ordered local declarations and operations.
That proof alone says nothing about whether the operand types match
the function signature.

## From an image to a file · #2834–#2836

The [function checker](../proofs/kernel-stack/codec/Functions.lean)
validates the original operations against the declared signatures,
stack types, reserved result slot and reset wrapper. The
[writer](../proofs/kernel-stack/codec/Serialize.lean) encodes
the six sections, keeps the first occurrence of each signature and
checks the file size. It never uses a successful decode to approve
its output. It does share the scalar profile rules with the reader.

The [file theorem](../proofs/kernel-stack/codec/Whole.lean) has two
premises. The compiler must return bytes and the source rank check must
pass. Lean derives the finite source evaluation, source reduction and
eventual execution of those bytes with matching integer or exact
arithmetic failure, for every incoming depth. It requires no measured
runtime result or per-file layout witness.

## Checking production files · #2837–#2838

The [replay](../proofs/kernel-stack/codec/codec_replay.py) rebuilt
all 18 programs from the pinned version 4 trial. All code sections
and all complete files matched. The 17 ranked entries also passed
the execution theorem. Recursive `countdown` has byte equality and
its prior concrete certificate. The [188-declaration receipt](../proofs/kernel-stack/codec/receipt.json)
reproduced byte for byte.

Changing the skipped literal in `danger` from 7 to 6 changes a single
byte. Both decoded files still return 64 with no arithmetic imports.
The writer rejects the replacement for the original source. Changing
a local declaration count instead makes the independent decoder fail.

The [single-file verifier](../proofs/kernel-stack/codec/README.md#verify-another-file)
also handles new scalar programs without a pinned compiler digest.
A [new example](../proofs/kernel-stack/codec/difference.spx) returned
128 after two subtractions and two negations. A variation using
division by zero produced arithmetic status 4. The command can return
the checked Wasm bytes directly. A supplied artifact must match a
fresh build exactly.

## What remains open

[Production compiler correctness](https://github.com/wavect/semaprax/issues/2528)
extends beyond this proof. The Lean writer can refuse. A successful
translation check for one Rust output does not establish that the Rust
compiler will always emit the corresponding bytes. This evidence
covers a memory-free scalar profile and modeled host behavior. General
source parsing and graph refinement, host and engine conformance,
memory, ownership, effects, arbitrary recursion and native code still
require separate evidence.
