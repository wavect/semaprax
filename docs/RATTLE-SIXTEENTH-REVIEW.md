# A verified Linux compiler for closed scalar modules

Status: Comparative review.

Audience: compiler and agent tooling contributors.

20 December 2026 · [Prior comparison](RATTLE-FIFTEENTH-REVIEW.md) · [Lean compiler](../proofs/postfix/ModuleTarget.lean) · [Reproduction](../proofs/postfix/README.md#standalone-module-compiler)

The previous benchmark found that the native release took longer to
launch than Rattle on every case-round. This experiment takes exactly
the same canonical `.spx` modules as the release build and compiles
them into freestanding x86-64 Linux executables. It also checks the
overflow branches in the original release files. These are separate
results with different proof boundaries.

## What happens to a module

Consider the [example module](../proofs/postfix/sample.spx).
Its final value is −21. Since the module has no inputs or effects,
the compiler can evaluate all its bindings in order and emit code
that prints `-21` and a newline. Reusing the
[packed output loop](RATTLE-FOURTEENTH-REVIEW.md#proof-obligations)
removes the need for the release executable’s loader, libc and `printf`
on this path. This optimization applies only to closed computations.

The [driver](../proofs/postfix/ModuleDriver.lean) reads up to 8,193 bytes
to distinguish EOF at the limit from an oversized file. The
[compiler](../proofs/postfix/ModuleTarget.lean) accepts at most 8,192
bytes. It extracts a proposed instruction list and requires the canonical
rendering to reproduce **every input byte**. Whitespace, the persistent
identity, binding names, return expression and final newline all matter.
A successful parse of just the right-hand sides is insufficient.

The fragment admits 1 through 31 ordered bindings, decimal digits,
negation, addition, subtraction and multiplication. Operands must
refer to earlier bindings. Shared values are allowed. The compiler
checks signed 64-bit overflow at each binding, including unused results.
The overflow control squares 9 five times and then returns a literal
zero. Publishing zero would hide the earlier failure.

### Proof chain

| Lean declaration | Guarantee |
| --- | --- |
| `ModuleTarget.sourceCorrect` | Every successful compilation from bytes has an exact canonical witness and one integer result shared by the source model, the Core Wasm interpreter model and the Linux output. |
| `ModuleTarget.correct` | The same property holds even when an untrusted caller provides the proposed operation list directly. |
| `ModuleTarget.emits` | The selected machine image prints the decimal line under the upstream process assumptions, including positive short writes. |
| `ModuleTarget.stale` and `failed` | A mismatched source or rejected evaluation emits no image. |
| `ModuleTarget.artifact` | The exact compiler result and an independent computation of the modeled Wasm result determine the printed line for that ELF. |

The process guarantee inherits the [pinned Linux model](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/x86-model/x86-demo/X86Demo/Output.lean)
and its reliable output and launch assumptions. It is conditional on
successful compilation. It does not prove that every mathematically
valid spelling compiles. The proof uses the bounded scalar semantics,
the upstream instruction and process model and Lean’s kernel. The CLI
transport and execution of Lean itself remain trusted. The replay checks
the concrete returned files against the pure definition before executing
them. No default `semaprax build` behavior changes.

## What happens in the original release

The [earlier register proofs](RATTLE-FIFTEENTH-REVIEW.md#where-the-processor-proof-stops)
left the branch after arithmetic to a restricted validator. That was
insufficient to infer which path the processor takes. The result bits
alone cannot distinguish a valid negative result from an overflowing
positive calculation.

[HelperBranch.lean](../proofs/postfix/HelperBranch.lean) preserves the
defined overflow flag in the upstream instruction semantics. For signed
multiplication, the parity, auxiliary carry, zero and sign flags can be
unspecified. The proof allows every such choice while retaining OF.
It then composes the arithmetic computation with the actual `jno`
instruction, which jumps only when OF is clear.

| Helper | First operation at byte 7 | Next instruction ends at | Signed displacement | Success destination |
| --- | --- | ---: | ---: | ---: |
| Addition | `add rsi, rdx` | 16 | +324 | 340 |
| Multiplication | `imul rax, rsi, 9` | 17 | +323 | 340 |
| Negation | `neg rsi` | 16 | +324 | 340 |

All offsets are relative to the helper entry. The theorem quantifies
over the load address with a low canonical target and over incoming
registers satisfying the stated operands. It checks the destination
register, next instruction pointer and memory preservation. The two
post-fetch instruction pointers are explicit inputs to the processor
computations.

The [replay](../benchmarks/cross-language-v1/repair_context/module_replay.py)
extracts both instructions from the digest-matched linked helper bodies.
It uses the operand sequence recorded for each of five additions,
thirteen multiplications and twenty-eight negations. Three counterexamples
exercise fallthrough on maximum signed integer plus one, maximum signed
integer times nine and negation of the minimum signed integer.

The scope ends at the next instruction. The release proof still relies on
the earlier validator for delivery of operands, the stack frame, calls,
the store at byte 340, reloads and later control flow. It does not cover
the complete error handler, the system loader or libc. The standalone
module compiler has a separate process theorem.

The [later Lean replay](OPT-FOLLOW-THROUGH.md#how-far-does-the-release-proof-reach)
extends the successful path through the store at byte 340 and the return
instruction in the same three helpers. The caller, error handlers and
instruction fetch remain outside that theorem.

## Executed comparison

The [focused Linux replay](https://github.com/wavect/semaprax/actions/runs/50565722234)
at `8b63ba890` passed. It built the unmodified Rattle example from
[pinned source](../proofs/postfix/exprc.sha256) using `--unproved`.
It rebuilt the release outputs with v0.10.1 and compared their exact
digests with the [prior observations](../proofs/postfix/native-isa-observations.json).
The new driver compiled those same nine generated modules. All nine
standalone images matched the independently emitted
[packed files](../proofs/postfix/packed-observations.json) byte for byte.
All 27 programs produced the expected lines, no stderr and zero status.

A separate tenth module reused a multiplication twice to compute 162.
It passed the proof and Linux execution checks and was excluded from
timings. Eight refusal cases covered empty input, a forward reference,
an out-of-range digit, 32 bindings, trailing whitespace, overflow,
invalid UTF-8 and an oversized file. The raw overflow invocation exited
with status 2 and no stdout. Lean also checked that changing the first
byte of each of the ten output files violated the compiler equation.

| Nine distinct files per target | Combined ELF bytes | Reduction with module target |
| --- | ---: | ---: |
| SEMAPRAX release native | 145,176 | 98.3% |
| Rattle `exprc` | 3,545 | 30.8% |
| Standalone module target | 2,452 | — |

The new files were smaller for every input against both baselines.
The release total excludes dynamically linked libraries.

### Wall-clock results

| Baseline | Baseline median | Module median | Paired difference | Module faster / tied / slower |
| --- | ---: | ---: | ---: | ---: |
| Rattle | 236.246 µs | 233.521 µs | −0.045 µs | 40 / 0 / 41 |
| Release native | 593.163 µs | 238.951 µs | −357.734 µs | 81 / 0 / 0 |

The [raw timings](../proofs/postfix/module-target-launches.json) cover
1,296 measured launches on one hosted Linux x86-64 worker. Each baseline
has a separate series of nine rounds. Every round warms each side once
per input, then runs ABBA BAAB or BAAB ABBA, alternating by input.
The shared recorder calls the baseline `direct` and the module target
`folded`. The digest includes the baseline name and comparison record.
Swapping entire timing series invalidates the check.

Each cell reports the median of nine round medians. Within a round,
each input contributes the median of four launches per side. The paired
column first subtracts the two medians for each input, then aggregates
the differences. It need not equal the difference between the two
aggregate times. Measurement covers process creation through exit and
captured output. It excludes compilation, proof checking and tokenization.

The module target removed the large launch penalty seen in the prior
release comparison. Against Rattle, the round differences ranged from
−5.836 to +7.780 µs. A 45 ns median difference with 40 wins and 41
losses provides no evidence of a consistent launch advantage. This
workload also cannot measure general arithmetic throughput.

### Input cost

Both pinned tokenizers counted **1,162** tokens in the modules consumed
by both SEMAPRAX compilers and **136** in the Rattle expressions.
The agent-facing postfix files cost **64** tokens before translation.
The [new target](../proofs/postfix/ModuleDriver.lean) consumes the modules
directly. The 52.9% saving applies only when an agent supplies the
short expression and a local translator generates the module. This
experiment changes the emitted machine code and leaves those input
costs unchanged. See the [matched-spacing control](RATTLE-FOURTEENTH-REVIEW.md#input-token-cost)
for the larger 375-input comparison.

### Replay boundaries

The hosted run used Lean 4.33.1 with the digest-verified
[upstream dependency build](https://github.com/wavect/semaprax/actions/runs/50552410901).
The [manual workflow](../.github/workflows/opt-module-target.yml) builds
those dependencies from source. The [published record](../proofs/postfix/module-target-observations.json)
contains image identities, proof digests, axiom inventories and refusal
names. The [offline report](../benchmarks/cross-language-v1/repair_context/module_report.py)
recounts input tokens, checks identities and proof inventories and
recomputes the timing summaries. A live run must reproduce the
deterministic record. Elapsed times can vary.
