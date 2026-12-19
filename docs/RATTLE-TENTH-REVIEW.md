# What happens to an expression on a second machine model?

Status: experiment record covering stack memory and output failures in the tested executables.

Audience: compiler contributors, tool authors and reviewers.

20 December 2026 · [Direct comparison and input costs](RATTLE-NINTH-REVIEW.md) · [Executable replay](../.github/workflows/opt-machine.yml)

The ninth review proved the value on an abstract stack and compared real
Linux executables. It assumed sufficient stack space and a successful output
write. Those assumptions matter. The earlier ELF ended with a zero exit
status even if the kernel returned an error from `write`. The next question
was whether an agent could rely on that status and whether a second machine
model would agree with the arithmetic and the result bytes.

## What upstream establishes

The upstream [Lean demo][demo] and [Rattle example][rattle] use dedicated
stack mappings and convert computed words to signed decimal output.
The Lean demo checks a one-byte write before advancing. Its correctness
theorem quantifies over launches under explicit host, seccomp, descriptor and
reliable-output assumptions. The stack reservation and the failure check
suggest two useful tests even when all successful outputs already agree.

[Anthropic's executable model][run] steps through x86-64 Linux guest
processes. Its [runner loop][loop] reports the first process's model steps
when requested. Some system calls still involve the host. A measurement is
one selected run in that implementation. A theorem about all possible
process executions needs the formal semantics and its hypotheses.

The pinned source stayed at [3237c1496][root]. We used the
[digest-pinned third-party build][dist] of the runner and the same upstream
`exprc` build as in the ninth review. That build uses `--unproved`.
We did not rebuild AnTT, recheck Anthropic's compiler, or import the entire
upstream machine model into the SEMAPRAX proofs.

## Machine-code proof boundaries

| Question | Evidence |
| --- | --- |
| How much space does the arithmetic body need? | [Stack.lean](../proofs/postfix/Stack.lean) checks capacity on every push. Evaluation of the right child retains one left result. The peak bound is at most the number of leaves and therefore at most 16 slots for 31 tree instructions. Each of the nine actual trees separately fits eight slots. [#1077][1077] |
| What does a push store? | [Memory.lean](../proofs/postfix/Memory.lean) defines downward eight-byte little-endian slots. The active stack is represented by its exact bytes. A pop reads a represented word, and a subsequent push may reuse the slot. Popped bytes need not be erased. [#1078][1078] |
| Can intermediate operations alter unrelated data? | [Refine.lean](../proofs/postfix/Refine.lean) gives each arithmetic opcode a concrete memory step. [Simulation.lean](../proofs/postfix/Simulation.lean) connects successful bounded execution to a sequence of these steps. Every byte below the reserved region and every byte at or above its upper end is unchanged. |
| Which code actually runs? | A fresh release-built SEMAPRAX emitter supplies each arithmetic payload. A host linker constructs the image. [Kernel replay](../benchmarks/cross-language-v1/repair_context/checked_kernel.py) embeds each entire ELF as numeric literals in Lean. It checks the reference expression, stack capacity, bounded execution, result, failure status and memory frame before launch. |
| What if output cannot be delivered? | [Checked.lean](../proofs/postfix/Checked.lean) checks a fixed terminal block. A comparison of the write return value against 8 determines the low byte of the exit status. Exactly 8 succeeds. A short write exposes only the delivered prefix and exits 1. An error exposes no bytes and exits 1. The receiver rejects failed or incomplete results. [#1081][1081] |

The proof assumes a mapped, writable scratch region, initially disjoint from
executable code and with an upper address below 2^64. It works for arbitrary
initial scratch contents and operand registers. The output theorem connects
the bytes at the final stack pointer to the bytes delivered by the modeled
write. It assumes Linux returns control to the next instruction. An
asynchronous signal or termination before return is outside this contract.
A short write may already have exposed a prefix. A consumer must check status
and length before interpreting it. The program makes one write attempt.

The byte-level semantics is specific to this executable subset. The proof
does not derive instruction meanings, Linux loading, permissions, interrupts
or scheduling from the full upstream model. The link between input bytes
and a mathematical tree still depends on the independent reader and the
finite grammar controls. The theorem constrains the actual nine images and
the modeled translation for bounded trees. It does not certify the production
SEMAPRAX compiler.

## Direct observations

For [#1079][1079] and [#1080][1080], the [model receipts](../proofs/postfix/model-observations.json)
bind the nine original SEMAPRAX images and nine Rattle images to the exact
native inventories from the preceding review. The [checked-write receipts](../proofs/postfix/write-observations.json)
cover nine replacement SEMAPRAX images. All 27 images produced their expected
bytes and status zero under seeds 1 and 17. The reported step counts were
identical for the two seeds in each case.

| Expression | Original SEMAPRAX | Checked SEMAPRAX | Rattle |
| --- | ---: | ---: | ---: |
| sample | 39 | 40 | 128 |
| subtract | 31 | 32 | 70 |
| negative | 31 | 32 | 94 |
| balanced | 41 | 42 | 102 |
| zero | 26 | 27 | 66 |
| depth | 61 | 62 | 123 |
| multiplication | 101 | 102 | 561 |
| token limit | 116 | 117 | 96 |
| whitespace | 26 | 27 | 66 |
| **Steps per seed** | 472 | 481 | 1306 |

The extra exit-status check costs one model step per program. It replaces
an unconditional zero exit code with a compare and a conditional status
byte. The new images are six bytes longer than the original images.

These are steps of the model's first process. They include setup and output.
Rattle reserves a separate stack and prints signed decimal text, so output
cost grows with the number of characters. SEMAPRAX writes a fixed eight-byte
word. In the repeated-negation case Rattle takes fewer steps. Neither
wall-clock performance nor behavior on broader workloads follows from this
small, intentionally varied corpus.

The direct input-cost result from the [previous measurements](RATTLE-NINTH-REVIEW.md#direct-paired-measurements)
still applies to these unchanged expressions. Both tokenizers counted 131
versus 136 tokens with matching spaces and 55 versus 127 with minimal
separators. The new output check is internal to the linker.

## Rechecking evidence

The [recorded run](https://github.com/wavect/semaprax/actions/runs/50551707408)
recompiled the proof sources from scratch and checked the literal images.
The worker uses Lean 4.34.0 and the verified SEMAPRAX v0.10.1 release. Each
of nine images generated seven audited theorems. The kernel also rejected
changes to the comparison, SETNE, operand order and a false capacity bound.
Each revised image returned 1 when Linux directed its output to `/dev/full`.
Partial positive writes are covered by the theorem. No physical short
write was induced.

The [receipt rerun](https://github.com/wavect/semaprax/actions/runs/50551828270)
checks both inventories for [#1082][1082]. It compares the source and proof
digests, input order, observed bytes, statuses and model counts. Negative
controls delete, add, reorder or replace cases, and change outputs, counts
or coverage. An [earlier proof attempt](https://github.com/wavect/semaprax/actions/runs/50551081146)
hit the hosted memory limit. Separating constant instruction decoding from
symbolic execution kept the same proof checks within the original cap.
The proof and checked-image worker has a 1,400 MiB limit. The independent
paired model worker has a 2,200 MiB limit. Both disable swap and network
during replay. Provisioning needs network access. No full repository gate
or production compiler rebuild ran.

[root]: https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56
[demo]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/x86-model/x86-demo/X86Demo/Compiler.lean
[rattle]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/examples/exprc/src/link.rt
[run]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/x86-model/x86-run/README.md
[loop]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/x86-model/x86-run/X86Run/Run/Main.lean#L363-L385
[dist]: https://github.com/mikamika06/rattleup/releases/tag/x86-run-3237c14
[1077]: https://github.com/wavect/semaprax/issues/1077
[1078]: https://github.com/wavect/semaprax/issues/1078
[1079]: https://github.com/wavect/semaprax/issues/1079
[1080]: https://github.com/wavect/semaprax/issues/1080
[1081]: https://github.com/wavect/semaprax/issues/1081
[1082]: https://github.com/wavect/semaprax/issues/1082
