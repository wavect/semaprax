# A Linux process theorem for the decimal expression target

Status: branch experiment for the bounded postfix example.

Audience: compiler contributors, tool authors and reviewers.

20 December 2026 · [Rebuild the proof](../.github/workflows/opt-process.yml) · [Replay instructions](../proofs/postfix/README.md#decimal-linux-process-proof)

This experiment addresses #1083 through #1087. It extends the
[tenth review](RATTLE-TENTH-REVIEW.md) with a second postfix target that
prints a signed decimal integer and a line feed. The previous binary-word
target and its separate checked-write tests remain available.

## Result

The [paired replay][paired] generated nine byte-identical pairs. Each
SEMAPRAX image was proved before the comparison. The Rattle executable
was built separately from the pinned `exprc` sources with `--unproved`.
Its output had to match both the earlier Rattle digest and the newly
proved SEMAPRAX file. A mismatch stops the comparison before launch.

| Expression | Decimal result | ELF bytes on each side | Model steps per side and seed |
| --- | ---: | ---: | ---: |
| Sample | -21 | 371 | 128 |
| Subtraction | 5 | 355 | 70 |
| Negative subtraction | -5 | 355 | 94 |
| Balanced tree | -7 | 380 | 102 |
| Zero | 0 | 343 | 66 |
| Maximum live depth | 44 | 427 | 123 |
| Multiplication chain | 1853020188851841 | 538 | 561 |
| Token limit | 1 | 433 | 96 |
| Whitespace limit | 1 | 343 | 66 |

All 18 native Linux launches and 36 model launches returned zero and the
expected output bytes. Each side needed 1,306 model steps in total with
seed 1 and again with seed 17. Equal work is what we expect from identical
ELFs. These counts give no evidence of a compilation or execution speedup.
The nine cases include two inputs with the same expression value and
identical code. They exercise different input limits.

The [matched input benchmark](RATTLE-NINTH-REVIEW.md) measured 131
SEMAPRAX tokens against 136 Rattle tokens with matched spacing, and 55
against 127 with minimal separators on both tokenizers. Those are costs
of the expression inputs. They exclude the translator source, Lean proof,
model execution, model prompts and repair attempts. The new comparison
keeps those expressions and removes the output-protocol difference.

## Evidence and replay

- The [proof record](../proofs/postfix/process-observations.json)
  binds the compiler and translator, actual plans, 54 case theorems,
  axiom inventories and four rejected mutations. Over 1,971 fixed
  grammar inputs the translator produced 356 expected plans and 1,615
  expected refusals. Missing and extra command-line arguments were refused.
- The [image list](../proofs/postfix/portable-images-observations.json)
  contains the exact kernel-checked files in corpus order as hexadecimal.
  The [execution record](../proofs/postfix/decimal-observations.json)
  binds the two pinned tools and each output to its image and seed.
- The [receipt checker](../benchmarks/cross-language-v1/repair_context/process_evidence.py)
  regenerates the proof inputs and compares the new records to each other,
  to the earlier independently captured Rattle execution and to the
  published files. Its tests drop a case, swap an image, remove a seed,
  delete a theorem, substitute a plan, change an exit status, introduce
  an unapproved axiom and omit a corruption control.
- The [clean replay at 06548832e](https://github.com/wavect/semaprax/actions/runs/50553801824)
  rebuilt the Lean dependency closure and reproduced the published files
  in one job. The replay exercised only this expression experiment.
- The [manual workflow](../.github/workflows/opt-process.yml) rebuilds the
  theorem from pinned source with a 4,608 MiB cap, two CPU cores worth of
  quota, no swap and no network during the Lean build. The execution job
  limits the model comparison to 2,200 MiB. The [replay guide](../proofs/postfix/README.md#decimal-linux-process-proof)
  describes the three commands and the tools they expect.

## Which part of Rattle matters here

Anthropic publishes two relevant expression examples. The Rattle program
[exprc][exprc] accepts a stream of words and writes an ELF. The Lean
[demo compiler][compiler] defines a tree, an instruction list, a portable
encoder and a Linux ELF layout. Its [correctness theorem][correct] starts
at that tree. It requires the complete file to fit below its stack. This
distinction makes it possible to prove a claim about a new front end
without trusting the command line parser in either demo.

The [upstream rebuild][build] used Lean 4.33.1 and the dependency closure
of `X86Demo.Proofs.Correct` at `3237c1496bb7566637d2bacf51c67d8c984d4e56`.
Lean reports `propext`, `Classical.choice` and `Quot.sound` for
`X86.Demo.compilerCorrect`. This run covers the expression theorem.
It does not rebuild the AnTT proof of the Rattle compiler.

[Rattle issue #13](https://github.com/anthropics/rattle/issues/13)
asks how a distributed compiler can be tied to source. This experiment
checks the SEMAPRAX release attestation and rebuilds the upstream Lean
theorem. The Rattle CLI build still uses a community toolchain, and the
executable model runner is a community binary. Their digests identify the
tools used. They cannot establish how the binaries were built.

[Upstream PR #176](https://github.com/anthropics/rattle/pull/176)
highlights a separate source of confusion about Linux versions.
The [process model](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56/x86-model/x86-user)
describes Linux 6.18. Ubuntu 24.04 identifies the hosted runner image.
The native launches sample that host. The proof quantifies over launches
in the model, and the executable runner delegates some work to its host.

## Following one expression

[portable.spx](../proofs/postfix/portable.spx) lowers `1 2 + 7 * ~`
to `7p2p1r+r*~` followed by a line feed. Each digit loads RAX. The letter
`p` pushes RAX, `r` pops RCX, and binary instructions update RAX using RCX.
The translator visits the right operand first so the left operand is
in RAX at subtraction. This reordering is specific to these pure,
total trees. No SEMAPRAX language evaluation rule changes.

[Portable.lean](../proofs/postfix/Portable.lean) defines the same plan
language independently. By induction on a tree of decimal digits, negation,
addition, subtraction and multiplication, decoding its plan gives exactly
the upstream instruction list. Appending the upstream stack setup,
decimal printer and exit sequence and using its portable assembler and
ELF writer gives the upstream executable. This construction shares the
assembler, linker and runtime with the Lean example.

The [generator](../benchmarks/cross-language-v1/repair_context/process_proof.py)
supplies a candidate tree, the input bytes, the observed plan and the image
as literals. The kernel checks the parser on those bytes, the plan on that
tree, the complete assembled image, the size premise, the signed output and
the source-level statement. Computation in `#eval` supplies candidate bytes
only. A changed operand, changed arithmetic operation, altered ELF magic
or corrupted exit instruction must fail the equality check.

## Assumptions

The [upstream process contract][claim] includes the modeled machine and
Linux behavior. The [demo][demo] assumes valid host settings and launch
parameters, permission for `write` and `exit_group`, open descriptor 1,
fair execution and an environment that accepts every write without
interference. A real failure such as a full output device is outside
this success theorem. The prior [checked write](RATTLE-TENTH-REVIEW.md)
has separate failure evidence.

The inductive proof covers every tree in the plan language. The actual
SEMAPRAX translator is validated per artifact. A native compiler bug
affecting some other input could still escape this corpus. The proof
does not establish the correctness of the production native or Wasm
backend, the Linux kernel, or the physical processor.

[exprc]: https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/examples/exprc
[compiler]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/x86-model/x86-demo/X86Demo/Compiler.lean
[correct]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/x86-model/x86-demo/X86Demo/Proofs/Correct.lean
[demo]: https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56/x86-model/x86-demo
[claim]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/x86-model/x86-user/docs/CLAIM.md
[paired]: https://github.com/wavect/semaprax/actions/runs/50553598855
[build]: https://github.com/wavect/semaprax/actions/runs/50552410901
