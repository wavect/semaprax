# Proving the expression compiler from source bytes

Status: Comparative review.

Audience: compiler and agent tooling contributors.

20 December 2026 · [Prior review](RATTLE-TWELFTH-REVIEW.md) · [Lean source](../proofs/postfix/SourceCompiler.lean) · [Focused replay](../.github/workflows/opt-source-proof.yml)

This review compares two SEMAPRAX expression targets with Anthropic's
[expression compiler](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/x86-model/x86-demo/X86Demo/Compiler.lean).
The upstream theorem starts from an expression tree and assumes the file
fits. The [previous SEMAPRAX proof](RATTLE-TWELFTH-REVIEW.md) checked
trees, output strings and files supplied by the replay. The new executable
Lean function takes the source bytes and a mode flag. It handles rejection,
selects the backend and constructs the entire Linux ELF.

## What the proof covers

For every input, `SourceCompiler.correct` establishes that rejection by
the parser gives no file and that successful parsing produces a file
satisfying `PrintsWhenRun` for the expression's signed decimal result
and newline. The theorem needs no caller-supplied tree, size, instruction
encoding, stack space or output hypothesis.

1. `step_mass` counts the total tree nodes on the parser stack. A
   literal adds one node. Negation replaces one tree with a tree one
   node larger. A binary operation combines two trees under one new
   node. In every case the total increases by one.
2. `scan_mass` lifts this invariant over the entire token stream. A
   successful parse leaves exactly one tree, so `parsed_bound` derives
   the 31-node bound needed by the previous direct machine proof.
3. Direct mode uses literal instruction encodings and the proved size
   bound. Optimized mode evaluates the closed expression and checks
   nonempty output, instruction encoding, file fit and stack room.
   Any failed specialization check selects the proved direct path.
4. `paired` proves both modes share the **same parsed tree and output**.
   It additionally relates the direct file to the exact upstream reference
   executable. The optimized path can use a different instruction stream.

The proof uses the [upstream machine and process specification](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/x86-model/x86-demo/X86Demo/Proofs/Correct.lean).
Its ready-launch, valid configuration, fairness and reliable output
assumptions apply. The model uses signed 64-bit expression evaluation.
This theorem is specific to the bounded postfix language, which accepts
ASCII digits, `+`, `-`, `*` and `~`, permits four whitespace characters,
and limits source length to 128 bytes and operand depth to eight.

## What actually ran

The [replay](../benchmarks/cross-language-v1/repair_context/source_replay.py)
builds `portable.spx`, `elf.spx` and `folded.spx` using the attested
SEMAPRAX release. The two independent encoders generate the machine code
without calling Lean or Rattle. The Lean definition serves as a reference
compiler. Its direct mode reuses upstream ELF packaging and its optimized
mode uses the assembler in the model. The replay compares the reference
compiler's output with the independently emitted files.

The kernel checks literal source and complete file equalities for each
accepted pair before launch. The runner also checks that changing the
source, the file header, an immediate or the selected mode breaks the
corresponding equality. These are translation checks for the observed
`.spx` outputs. The general theorem covers the Lean definition. Its proof
does not extend automatically to the SEMAPRAX compiler implementation,
Lean executable runtime, external loader, Python harness or other languages.

The two compilers accept different textual spellings. The Rattle CLI
receives the same parsed operations in its word notation. Its complete
ELF must match the proved direct file. Both executables must print the
expected bytes, exit successfully, signal failure on `/dev/full` and
produce the same expected result under two x86 model seeds. The
[toolchain provenance limits](RATTLE-ELEVENTH-REVIEW.md) apply.

## Size and execution results

The [initial run](https://github.com/wavect/semaprax/actions/runs/50559058509)
checked 363 distinct accepted files and 1,615 refusals. The accepted
inventory includes the 356 successes from the pinned grammar, nine
existing examples and two probes around a page allocation boundary.
Inputs with identical bytes count once. The 48 inputs with at least two
operators form an overlapping subset.

| Input group | Rattle ELF bytes | Folded ELF bytes | Rattle model steps | Folded model steps |
| --- | ---: | ---: | ---: | ---: |
| All 363 | 129,664 | 102,957 | 31,348 | 24,432 |
| Grammar subset of 356 | 126,570 | 100,828 | 30,038 | 23,548 |
| At least two operators, 48 | 17,901 | 13,864 | 5,213 | 3,949 |

Every folded image was smaller and each used fewer model steps at both
seeds. The table gives totals for one seed. Seeds 1 and 17 yielded the same
totals. The full set required 726 ordinary Linux launches, 726 failed-write
controls and 1,452 model runs before the separate timing experiment.

These are closed expressions. The folded target computes the result
during compilation and specializes the decimal output code. Rattle emits
instructions to evaluate the expression in the guest. The table excludes
compilation cost. The observed 20.6% size reduction and 22.1% reduction
in model steps do not predict the performance of arbitrary programs.

## Input tokens

The normalized comparison uses an identical operation sequence on both
sides. Minimal layout removes optional whitespace. Spaced layout puts one
space between tokens and ends with a newline. In the executed layout,
SEMAPRAX gets the original bytes, including any padding, and Rattle gets
the space-separated spelling with a final newline. The counts measure
expression inputs only. They exclude traces, prompts, model output and
compiler source.

| Tokenizer | Layout | SEMAPRAX | Rattle | Fewer / tied / more |
| --- | --- | ---: | ---: | ---: |
| cl100k_base | Executed | 866 | 2,002 | 359 / 2 / 2 |
| o200k_base | Executed | 864 | 2,002 | 359 / 2 / 2 |
| cl100k_base | Matched spaces | 1,671 | 2,002 | 331 / 32 / 0 |
| o200k_base | Matched spaces | 1,671 | 2,002 | 331 / 32 / 0 |
| cl100k_base | Minimal | 854 | 1,639 | 349 / 14 / 0 |
| o200k_base | Minimal | 852 | 1,639 | 349 / 14 / 0 |

On the actual compiler inputs, SEMAPRAX used **56.7% fewer tokens with
cl100k_base and 56.8% fewer with o200k_base**. The two losses were the
128-byte padding case and a single digit surrounded by mixed whitespace.
Rattle received a normalized one-digit input in both cases. With matched
spaces, the reduction was **16.5%** on both tokenizers. For the 48
multi-operator inputs, matched spacing reduced 467 tokens to 437
(**6.4%**). Whitespace and workload selection materially affect the result.

## Linux launch time

The [timing replay](https://github.com/wavect/semaprax/actions/runs/50560316284)
used one hosted Linux x86-64 runner. The [raw observations](../proofs/postfix/launch-observations.json)
retain eight timings per input after one warm-up per executable. A is the
byte-checked Rattle output and B is the folded executable. Even-numbered
cases used ABBA BAAB, odd-numbered cases BAAB ABBA. Every invocation had
to return zero, an exact stdout result and empty stderr.

A sample includes Python's subprocess call, Linux startup, guest
execution, output capture and process completion. File creation and
compilation occur outside the timer. The [analysis](../benchmarks/cross-language-v1/repair_context/launch_pairs.py)
takes each program's median of four readings and subtracts A from B
within each input, giving 363 paired differences from 2,904 timed launches.

| Statistic | Observation |
| --- | ---: |
| Median of Rattle per-input medians | 113.276 µs |
| Median of folded per-input medians | 113.649 µs |
| Median paired difference | +0.232 µs |
| Middle 50% of paired differences | −2.599 to +2.732 µs |
| Folded faster / tied / slower | 176 / 0 / 187 |

There was **no demonstrated wall-clock speedup**. The measured median
difference slightly favored Rattle and was small compared with the
variation across pairs. This run cannot separate process-launch overhead
from guest work or establish a portable latency ordering.

## Reproduction and limits

The [deterministic record](../proofs/postfix/source-observations.json)
binds the comparison to source files, tools, per-pair digest, driver
output and kernel proof transcript. It excludes timing. The hosted
comparison at `bc2d17387` used the SHA-256-checked upstream Lean build
from [an earlier job](https://github.com/wavect/semaprax/actions/runs/50552410901)
and checked the local proof modules anew. The manual workflow rebuilds
the upstream modules from their pinned source using the same build step
as the [prior clean replay](https://github.com/wavect/semaprax/actions/runs/50557214475).
It checks the deterministic record and recomputes historical statistics
while allowing new launch timings to vary.

For [standalone compilation](../proofs/postfix/README.md#compile-a-new-expression-with-the-proved-function)
use the documented Lean environment. To recalculate the historical timing
summary without building a compiler, run the following from the repository root.

```sh
python3 -B benchmarks/cross-language-v1/repair_context/launch_pairs.py
```
