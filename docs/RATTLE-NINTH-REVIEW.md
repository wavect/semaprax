# From an expression to a running Linux executable

Status: experiment record covering generated x86-64 executable bytes and measured behavior.

Audience: compiler contributors, tool authors and reviewers.

19 December 2026 · [Reproduce the comparison](../proofs/postfix/README.md#build-and-check-actual-x86-64-programs) · [SEMAPRAX record](../proofs/postfix/x86-observations.json) · [Rattle record](../proofs/postfix/exprc-observations.json)

The [eighth review](RATTLE-EIGHTH-REVIEW.md) ended at mathematical models,
generated source and three observed execution engines. Two questions remained.
Does the actual machine code produce the modeled result? How many tokens does
each example need on the same work?

**All nine pairs of x86-64 Linux programs returned the same integers.** Lean
checked every byte of the nine SEMAPRAX executable images against a proved
translation before execution. With one space per token boundary and a final
LF, the SEMAPRAX expressions used 131 tokens and Rattle used 136. Removing
all optional separators widened the difference to 55 versus 127. That is
primarily a property of the two small input grammars.

## What Rattle does differently

Rattle main remained at [3237c1496][root]. The inventory of 141 open issues
and 111 open PRs had the same numbers and titles as the previous snapshot.
This pass followed the [example][example] through the assembler, loader and
process boundary, then built and ran the unmodified upstream sources.

- The [evaluator][evaluate] schedules visits and emits instructions using
  an explicit task stack. It can describe subcomputations by the register
  result they leave behind. The [assembler][assembler] connects instruction
  encodings to a separate x86 model. Its proof surface includes target
  semantics beyond this one example.
- The [ELF writer][elf] reserves a second, writable segment for the stack
  and sizes it from the image. The [linker][linker] sets the stack pointer,
  converts a signed word to decimal digits, adds a newline, writes the
  characters and exits the process group. Its [process contract][process]
  quantifies over launches under stated host, descriptor, syscall, fairness
  and write assumptions. The command-line parser is outside that functional
  contract.
- SEMAPRAX can avoid generating an expression tree or revisiting it during
  emission. The input is already in evaluation order. The new
  [SEMAPRAX emitter](../proofs/postfix/x86.spx) validates a byte at a time
  and appends an instruction sequence for each token. It publishes only
  on success, encodes the output as hex for transport and has no executable
  launch authority. The proof checker separately reconstructs a tree from
  each input. A defect shared by both readers remains possible.
- For the sample, our 173-byte ELF uses the process stack and writes eight
  raw bytes. Rattle's 371-byte ELF includes a separate stack segment and
  decimal printing. These interface choices explain why smaller images alone
  cannot establish a better optimizer. Rattle admits signed 64-bit literals,
  wrapping arithmetic and bitwise operators beyond this common subset.

## What is actually proved

[Issue 1067][1067] adds the second backend to this example. It does not
replace the production SEMAPRAX compiler. For `72-` the payload is
`6a 07 6a 02 59 58 48 29 c8 50`. It pushes 7 and 2, pops the right operand
into RCX and the left into RAX, subtracts RCX from RAX and pushes 5.

1. [X86.lean](../proofs/postfix/X86.lean) addresses [1066][1066]. Its
   decoder consumes the concrete opcodes. The continuation theorem gives
   the same behavior for every byte suffix, initial RAX and RCX and
   preexisting stack tail as starting that suffix with the computed word
   on the stack and the specified register values. This supports induction
   over expressions without assuming that a child preserves scratch registers.
2. [Linux.lean](../proofs/postfix/Linux.lean) addresses [1068][1068].
   A 120-byte ELF64 header places entry at `0x400078` in one read-execute
   segment. An arithmetic body ends in a fixed 29-byte block. The model
   checks the canonical header, body length and exact block, then models
   its moves, write to descriptor 1 and single-thread exit. The `compiled`
   theorem proves the byte list and status zero for every expression tree
   with at most 31 instructions. The bound also caps the body at 217 bytes.
3. [1076][1076] connects those observations to the signed mathematical
   value. `read_word` reconstructs any 64-bit word from its eight bytes.
   `signed_result` uses the [arithmetic bound](../proofs/postfix/Model.lean)
   to rule out a discrepancy from signed wraparound. The receiver decodes
   the word. The executable itself does no decimal formatting.
4. For [1069][1069] the [kernel replay](../benchmarks/cross-language-v1/repair_context/x86_kernel.py)
   embeds the complete image as a literal list of numbers. For each of nine
   programs, Lean checks definitional equality with the modeled image and
   derives an exact result equation using the general theorem. The harness
   checks the printed axiom inventory for every named result, allowing only
   `propext` and `Quot.sound`. A missing result or an unrecognized dependency
   fails the check. Separate probes change the header, operand, opcode and
   final syscall. Each must fail the equality proof.
5. [1070][1070] binds those exact bytes to the executable immediately before
   running it. The nine recorded signed results also match the source hashes
   and answers from the [prior three-engine run](../proofs/postfix/linux-observations.json).
   [1072][1072] checks the new emitter against the pinned 1,971-input grammar
   separately. All 356 successes matched expected bytes and 1,615 refusals
   produced exit 2, empty stdout and exact stderr. Two usage checks also
   passed. Grammar outputs are never launched.

**Remaining trust boundary.** The decoder and loader describe the emitted
subset. They assume that the host maps this image, provides enough disjoint
writable stack, implements the modeled instructions and little-endian memory
as specified, allows a successful eight-byte write and exits normally.
The model abstracts flags, faults, asynchronous events and unused registers.
It does not derive these properties from a full ISA, MMU or Linux model.
The correspondence from a file to a tree and from SEMAPRAX source to the
emitter binary is tested. For the nine cases the image proof constrains the
actual output even if the emitter is wrong. It cannot certify every output
of the translator. Rattle's independent machine model and process-level
reasoning remain stronger in this respect.

## Direct paired measurements

For [1071][1071] we built exactly the eight [pinned source files](../proofs/postfix/exprc.sha256)
from upstream using the [community image][docker] distributed with the
[rattleup compiler][rattleup]. The [build script](../proofs/postfix/build-exprc.sh)
pins the amd64 image digest, checks the compiler binary and upstream revision,
and builds the CLI with `--unproved`. The CLI digest and nine generated image
digests reproduced. The experiment ran the Rattle programs and checked four
syntax refusals. It did **not** recheck Rattle's AnTT proofs.

For [1075][1075] every pair uses the same digits and operator sequence.
For instance, `7 2 -` and `7 2 sub` are space matched. In compact mode
`72-` is legal in the SEMAPRAX example. Rattle must retain the separators
in `7 2 sub` because `72` denotes one integer. Both omit the final LF in
compact mode. Recompiling each alternate spelling produced exactly the same
image in its respective toolchain. Both tiktoken 0.12.0 vocabularies,
`cl100k_base` and `o200k_base`, returned the same counts for every cell.

| Case | Original SEMAPRAX | Spaced SEMAPRAX | Spaced Rattle | Compact SEMAPRAX | Compact Rattle | ELF bytes SEMAPRAX / Rattle |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| sample | 9 | 9 | 9 | 5 | 8 | 173 / 371 |
| subtract | 2 | 4 | 5 | 2 | 4 | 159 / 355 |
| negative | 5 | 4 | 5 | 2 | 4 | 159 / 355 |
| balanced | 4 | 10 | 11 | 4 | 10 | 176 / 380 |
| zero | 1 | 2 | 2 | 1 | 1 | 151 / 343 |
| depth | 5 | 22 | 23 | 5 | 22 | 207 / 427 |
| multiplication | 30 | 46 | 47 | 30 | 46 | 286 / 538 |
| token limit | 5 | 32 | 32 | 5 | 31 | 301 / 433 |
| whitespace | 3 | 2 | 2 | 1 | 1 | 151 / 343 |
| **Tokens** | **64** | **131** | **136** | **55** | **127** | |

The original 64 versus 136 comparison mixes different layouts. Matching
spacing leaves a **3.7%** reduction. Compact inputs save **56.7%**. The
depth and repeated-negation examples contribute 43 of the 72 tokens saved.
Two one-digit examples tie in compact mode. These are deliberately selected
boundary cases, including a repeated value with different whitespace.
They cannot estimate general language verbosity, paid model cost, agent
success rates or the performance of either compiler. The previous 66%
trace-delivery improvement concerns a separate response representation.

## Reproducibility and design decisions

- [Issue 181](https://github.com/anthropics/rattle/issues/181) and
  [PR 252](https://github.com/anthropics/rattle/pull/252) describe checker
  distribution and path sensitivity. The [workflow](../.github/workflows/opt-x86.yml)
  uses a fixed container path and records the exact compiler, CLI, Lean
  modules and output identities. A matching digest supports replay. It
  does not establish that a third-party toolchain faithfully implements its
  source.
- [PR 177](https://github.com/anthropics/rattle/pull/177) turns known
  soundness concerns into executable regressions. Independent byte mutations
  and kernel rejection probes serve distinct purposes here. The Python
  reader rejects each single-byte mutation of the subtraction fixture, and
  the kernel independently checks four targeted changes.
- [PR 211](https://github.com/anthropics/rattle/pull/211) illustrates how
  guest output can inadvertently control a host. Fixed filenames, argument
  vectors, bounded outputs and isolated execution prevent the example from
  interpreting a guest result as a command. [PR 105](https://github.com/anthropics/rattle/pull/105)
  and [PR 219](https://github.com/anthropics/rattle/pull/219) present
  proof-checker optimizations. We retained exact comparisons and audited
  dependency inventories. No upstream speedup figure is assumed here.
- The [first run](https://github.com/wavect/semaprax/actions/runs/50548632736)
  checked the instruction theorem and grammar but failed to start the
  comparison service. The [next run](https://github.com/wavect/semaprax/actions/runs/50548803467)
  ran upstream programs. The [first complete image run](https://github.com/wavect/semaprax/actions/runs/50548956553)
  checked nine literals and four deliberate corruptions. An initial
  [signed theorem failure](https://github.com/wavect/semaprax/actions/runs/50549146567)
  blocked SEMAPRAX execution in that run. The [corrected run](https://github.com/wavect/semaprax/actions/runs/50549322615)
  at `a617a8865` supplied both published records. [The independent rerun](https://github.com/wavect/semaprax/actions/runs/50549430839)
  at `9c230a82b` passed 12 tests, all named proof checks, both execution
  paths and the receipt comparison for [1073][1073].
- Provisioning requires network access. The compilation of Rattle sources
  and the isolated guest replays use one worker at a time, no networking
  and 1,400 MiB memory limits with swap disabled. SEMAPRAX v0.10.1 built
  the new emitter. The branch compiler and the full repository gate were
  outside this run. No product support or completion matrix row changes.

The next substantial proof step is to refine the small decoder against an
independent x86 semantics and to formalize stack mapping and observable
I/O. The measured layout effect also makes a case for testing compact
machine-readable requests against complete agent tasks before changing
general language syntax.

[root]: https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56
[example]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/examples/exprc/README.md
[evaluate]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/examples/exprc/src/evaluate.rt
[assembler]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/examples/exprc/src/assembler.rt
[elf]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/examples/exprc/src/elf.rt
[linker]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/examples/exprc/src/link.rt
[process]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/examples/exprc/specs/Process.antt#L96-L111
[docker]: https://github.com/nwnuyhs/rattle-docker
[rattleup]: https://github.com/mikamika06/rattleup/releases/tag/rattle-3237c1496
[1066]: https://github.com/wavect/semaprax/issues/1066
[1067]: https://github.com/wavect/semaprax/issues/1067
[1068]: https://github.com/wavect/semaprax/issues/1068
[1069]: https://github.com/wavect/semaprax/issues/1069
[1070]: https://github.com/wavect/semaprax/issues/1070
[1071]: https://github.com/wavect/semaprax/issues/1071
[1072]: https://github.com/wavect/semaprax/issues/1072
[1073]: https://github.com/wavect/semaprax/issues/1073
[1075]: https://github.com/wavect/semaprax/issues/1075
[1076]: https://github.com/wavect/semaprax/issues/1076
