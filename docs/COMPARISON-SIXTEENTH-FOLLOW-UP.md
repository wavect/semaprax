# Cross-project follow-up XVI

Status: Follow-up study of selected workloads.

Audience: Compiler contributors and benchmark maintainers.

The [selector proofs](COMPARISON-THIRTEENTH-FOLLOW-UP.md) checked
comparisons and conditional selection. The outstanding [production proof
issue](https://github.com/wavect/semaprax/issues/2528) also calls for checked
arithmetic and failure behavior. This pass tests that gap directly on
SEMAPRAX. It makes no comparative timing or general superiority claim.

## A discrepancy in the source model · #2796

For a dividend of −7 and divisor of 3 the old Lean definitions returned
a quotient of −3 and a remainder of 2. The
[Rust evaluator](../src/kernel_zero/eval.rs) and browser imports return
−2 and −1. The old model could therefore support a proof about the
wrong answer even when every proof obligation passed.

[Kernel-0](../proofs/kernel0-lean/Kernel0.lean) now uses truncating
division and remainder. Six examples cover the four sign combinations,
zero and the minimum integer with −1. The latter faults even for the
mathematically representable remainder zero. The [import model](../proofs/wasm-arithmetic/Host.lean)
separately computes unsigned magnitudes and signs. Lean proves agreement
after erasing the host error labels and proves that successful results
fit the signed lane. The focused Kernel-0 checks retained all 48 signatures,
15 source regions and 53 axiom checks. Reverting the two arithmetic
operators made the source checks fail.

## From a failing operation to an exported result · #2797 and #2798

For `x % y + -x` with `x = i64::MIN` and `y = 0`, both operands
would fail. Only the remainder executes. The first call reports code 6.
Reversing the operands would select code 8. The [source proof](../proofs/wasm-arithmetic/Source.lean)
constructs actual Kernel-0 small steps to a value or a fault in context.
It separately records the operation that selected the status.

The [machine proof](../proofs/wasm-arithmetic/Machine.lean) allows
arbitrary continuations. The [module theorem](../proofs/wasm-arithmetic/Module.lean)
binds the source, typed imports, frames and arithmetic bytecode.
Once admitted, the exported call corresponds to that source reduction
for every pair of signed 64-bit inputs and every incoming 32-bit depth.
The wrapper resets depth on each call. Success restores zero and a
throwing import leaves one in the model.

## Replaying the emitted code · #2799

The [receipt](../proofs/wasm-arithmetic/receipt.json) covers 15 freshly
emitted modules. Lean checked each instance and rejected 115 deliberate
source and module changes, including import swaps and operand reversals.
All 76 reported axiom inventories passed the allowlist. Of those, 24
belong to the new arithmetic theorems and their concrete instances.

Each of two independent instances ran the same 5,685 calls. There were
1,328 successes, 4,357 failures across all eight codes and 158 transitions
from failure to success per instance. The first instance ran unchanged.
The second exposed an ordered trace at the import boundary. Every result
and trace agreed with an independent Python oracle. Each module also
survived 257 consecutive failures and returned the next expected value.

The [replay instructions](../proofs/wasm-arithmetic/README.md) describe
the exact profile. The run used the existing local direct CLI build and
freshly emitted artifacts. Its receipt pins the binaries. The theorem
is conditional on admission and uses handwritten instruction and host
semantics. The JavaScript observations are finite. The proof does not
establish that the Rust compiler always produces admissible output or
that arbitrary programs preserve semantics across targets. General
control flow, memory, ownership, cleanup and runtime correctness remain
open under #2528.
