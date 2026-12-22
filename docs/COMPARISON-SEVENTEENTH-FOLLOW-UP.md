# Cross-project follow-up XVII

Status: Follow-up study of selected workloads.

Audience: Compiler contributors and benchmark maintainers.

The [previous arithmetic proof](COMPARISON-SIXTEENTH-FOLLOW-UP.md)
handled a fixed two-input export. It could not express a call into a
different function, a let-bound value or an operand that is deliberately
skipped. A larger table of passing arithmetic examples would still leave
these questions unanswered.

## Does evaluation order survive lowering? · #2803, #2804, #2806, #2807

[KernelStack](../proofs/kernel-stack/README.md) proves a general
implication over a function table and binding environment. Given a
finite evaluation derivation, Lean constructs a Kernel-0 reduction
sequence and a matching symbolic stack execution. This covers all twelve
forms of `Kernel0.Expr`. The argument-list proof handles failures
before the callee is entered. The substitution proof handles an arbitrary
number of surrounding binders.

The executable stack machine uses only the compiled table, instructions,
environment and operand stack. Every symbolic run gives its outcome in
that machine once the nesting budget is large enough. Two finite runs
on the same inputs must give identical outcomes. This also establishes
uniqueness for the environment evaluation.

Three examples show why the rules matter.

- [Competing faults](../proofs/kernel-stack/cases/first.spx) passes
  `7 / 0` and `7 % 0` to a function that would return its second argument.
  The first argument selects division status 4. In the
  [second-argument case](../proofs/kernel-stack/cases/second.spx) the
  first argument succeeds and the second selects remainder status 6.
- [Lazy branches](../proofs/kernel-stack/cases/lazy.spx) places a
  zero-divisor call behind both `false &&` and `true ||`. Neither call
  executes. The selected branch returns 64.
- [Recursive calls](../proofs/kernel-stack/cases/countdown.spx) exercise
  separate parameter environments. The result is 21. This concrete
  finite derivation gives no general termination guarantee for recursion.

## What connects the proof to the compiler? · #2805 and #2808

[Agreement](../proofs/kernel-stack/Agreement.lean) checks that the same
Kernel-0 program renders to the literal source bytes and compiles to a
symbolic table whose reference encoding matches every byte of the emitted
Core Wasm file. It includes a bounded source evaluation and a separate
bounded execution of that table. Both must produce the exact result
observed by the emitted JavaScript runtime in Node.

The [original receipt](https://github.com/wavect/semaprax/blob/a1dda6c185bdcaa814f149b39327eca90fb4d8d1/proofs/kernel-stack/receipt.json) covers 18 locally
compiled modules with 37 source functions. Ten returned integers and
eight selected distinct arithmetic faults. The proof checks include
18 source edits and 18 Wasm changes. The axiom audit checked 117
reported inventories, including 65 new results and concrete checks.

An additional [negative test](../proofs/kernel-stack/test_replay.py)
redirects the entry wrapper to a different zero-argument function of
the same type. Node accepts the altered module. Lean rejects its byte
equality, a changed source name and a false observed status. The
source evaluator and the instruction machine each independently
refute the wrong status. The failed run supplies no certificate.

The depth test uses the recursive program with successively larger
inputs. At 255 and 256 active frames the runtime returned the expected
sums. At 257 it reported `semaprax.runtime.v1` code 1. This is separate
runtime evidence. The proof covers finite symbolic evaluations without
the engine's physical resource limits. The validator rejects runtime
depth failures instead of treating them as arithmetic failures.

## What remains under [#2528](https://github.com/wavect/semaprax/issues/2528)

The general proof concerns symbolic instructions. The concrete
validation checks exact Wasm encoding and observes execution. It does
not prove a formal Wasm engine executes those bytes according to the
symbolic machine, or that every admitted Rust compiler input produces
such a module. Parser correctness, wider language constructs such as
memory and ownership, and production native target semantics also
remain open. This batch makes no cross-language speed claim.
