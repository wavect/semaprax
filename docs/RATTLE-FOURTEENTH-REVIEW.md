# Packed output with a short-write proof

Status: Comparative review.

Audience: compiler and agent tooling contributors.

20 December 2026 · [Prior review](RATTLE-THIRTEENTH-REVIEW.md) · [Machine proof](../proofs/postfix/Packed.lean) · [Linux replay](../.github/workflows/opt-packed.yml)

The previous expression compiler emitted less code and required fewer
x86 model steps than Rattle. Timing 363 pairs on Linux showed no
wall-clock advantage. The earlier programs still made a separate write
for each character. This review tests an alternative that requests the
entire decimal line in one system call and retries only the unwritten
suffix.

## How the output program works

The new [SEMAPRAX encoder](../proofs/postfix/packed.spx) receives the
same validated instruction plan as the [previous target](../proofs/postfix/folded.spx).
It evaluates the closed expression during compilation. It includes the
sign and final newline, packs groups of eight bytes as little-endian
words, then pushes the words in reverse order. The first byte to print
is at the stack pointer. The program uses a short immediate for groups
of four or fewer ASCII characters. The final partial word is zero padded
and the requested length excludes the padding.

For example, the expression `1 2 + 7 * ~` computes −21. Its output bytes
are `2d 32 31 0a`. If a write accepts only `2d 32`, the next request must
begin at `31` with length two. Repeating the original request would
duplicate the sign and first digit. Dropping the whole buffer would
silently lose the last digit and newline.

The loop saves the cursor in RSI and the remaining count in RDX.
Subtracting one from the returned count checks for zero progress and
Linux error returns. That branch exits with status one. On positive
progress it restores the count, advances the cursor, subtracts the count
from the remaining length and exits successfully only when nothing
remains.

## Proof obligations

[Packed.lean](../proofs/postfix/Packed.lean) uses the upstream
[program logic](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/x86-model/x86-demo/X86Demo/Proofs/Logic.lean)
and the [same reliable-output world](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/x86-model/x86-demo/X86Demo/Output.lean).
It makes no assumption that a write transfers the full request.

| Declaration | What it establishes |
| --- | --- |
| `buffer` | The unread suffix lies in readable guest memory at the current cursor. |
| `writeBlock` | A permitted reply transfers between one byte and the remaining length. Its trace adds precisely that prefix. |
| `send` | The cursor and length stay synchronized, and each retry strictly reduces the remaining length. |
| `pushAll` | Reversed pushes place the words in output order without exceeding the reserved stack. |
| `runProgram` | The setup, loop and exit together produce the requested trace. |
| `certified` | Instruction execution and ELF loading imply the Linux process result under the model's launch assumptions. |
| `correct` | The Lean compiler rejects parse failures and prints the source result on every accepted input. |
| `triple` | The three compiler outputs share one parsed tree and one decimal line. Direct mode produces the exact Rattle reference file. |

The optimizing definition checks the packed bytes, the 24-byte bound,
file fit, instruction encodings and stack room. If any check fails it
selects the already proved direct path. The replay rejects a packed file
identical to the direct file, so a fallback cannot inflate the comparison.

The universal result covers the executable Lean definition on the
[bounded postfix language](RATTLE-THIRTEENTH-REVIEW.md). The independent
SEMAPRAX emitters are validated per binary. The model requires a valid
launch, a fair run, a writable stdout with reliable positive progress and
the specified syscall permissions. The `/dev/full` experiment checks
the error branch separately. The proof does not cover a permanent
stall, arbitrary host interference or general production backend correctness.
Adapted upstream material is covered by the [license](../proofs/postfix/third-party/rattle/LICENSE)
and [notice](../proofs/postfix/third-party/rattle/NOTICE).

## Experiment

The [replay](../benchmarks/cross-language-v1/repair_context/packed_replay.py)
retains the original 363 cases in order. Twelve powers of nine add the
missing widths, covering every output length from 2 to 17 bytes including
the newline. Before running a generated program, the Lean kernel checks
all three complete files against the literal source bytes. Five negative
checks alter the ELF magic, the first immediate, the requested length,
the cursor increment and the retry branch on a sample image.

The [benchmark](../benchmarks/cross-language-v1/repair_context/packed_metrics.py)
requires the real pinned Rattle `exprc` to regenerate the approved direct
bytes for each case. The three roles are Rattle, the prior per-character
folded implementation and the new packed implementation. Each must
return the expected status and exact output on Linux, fail on `/dev/full`
and produce the expected result in the executable x86 model under seeds
1 and 17. File sizes and model steps exclude compilation. Both SEMAPRAX
optimizations specialize closed expressions. The Rattle program computes
the value in the guest.

## Results on 375 inputs

The [hosted replay at 0de666130](https://github.com/wavect/semaprax/actions/runs/50562202394)
checked 1,125 files against the common theorem. Each passed an ordinary
Linux launch and a failed-write control. Both model seeds gave the same
totals across 2,250 model runs. [Per-case evidence](../proofs/postfix/packed-observations.json)
includes image digests, byte counts and steps for each seed.

| Implementation | Total ELF bytes | Total guest steps per seed |
| --- | ---: | ---: |
| Rattle `exprc` | 135,106 | 35,506 |
| SEMAPRAX folded | 107,121 | 27,426 |
| SEMAPRAX packed | 101,384 | 11,645 |

Packed output reduced total bytes by **25.0%** and model steps by
**67.2%** against Rattle. Against the previous folded version, those
reductions were 5.4% and 57.5%. Packed output improved both measures
for every input at both seeds. On just the original 363 cases it used
98,032 bytes and 11,257 steps per seed. The two earlier totals matched
the [previous record](../proofs/postfix/source-observations.json) exactly.
The additional long outputs contributed disproportionately to the step
reduction.

### Linux launch time

Each comparison timed two programs in counterbalanced order on the
same hosted Linux x86-64 runner. Per case and comparison, each program
ran once to warm up and four more times for measurement. The totals
were 1,500 warm-ups and 6,000 timed executions. A sample covers the
Python subprocess call, Linux startup, execution, output capture and
process completion. All statuses and output bytes were checked. The
paired statistic subtracts the baseline median from the packed median
for each input, then takes the median of those differences.

| Baseline and raw times | Median paired difference | Middle 50% of differences | Packed faster / tied / slower |
| --- | ---: | ---: | ---: |
| [Rattle](../proofs/postfix/packed-direct-launches.json) | −1.077 µs | −3.631 to +1.267 µs | 235 / 0 / 140 |
| [Previous folded](../proofs/postfix/packed-folded-launches.json) | −1.017 µs | −3.776 to +1.367 µs | 235 / 0 / 140 |

For compatibility the shared timing format names the baseline slot
`direct_median_ns` and the candidate slot `folded_median_ns`. Here A is
the baseline named by each file and B is always packed. Each file
contains a separate run. The two comparisons happened to give the same
win count. On the original 363 inputs, packed won 225 pairs against
Rattle and 224 against the previous target. The measured median advantage
was small relative to variation on this host. These observations cannot
establish a portable speedup or a compile-time advantage.

### Input token cost

Both SEMAPRAX targets consume the same input notation. Packing output
changes the executable only. The [offline recount](../proofs/postfix/packed-tokens.json)
uses the same 375 source files and the operation spellings supplied to
the Rattle CLI. It includes the two whitespace losses described in the
[prior review](RATTLE-THIRTEENTH-REVIEW.md#input-tokens).

| Layout | Rattle, both tokenizers | SEMAPRAX cl100k_base | SEMAPRAX o200k_base | Fewer / tied / more |
| --- | ---: | ---: | ---: | ---: |
| Executed input | 2,332 | 1,070 | 1,068 | 371 / 2 / 2 |
| Matched spaces | 2,332 | 1,989 | 1,989 | 343 / 32 / 0 |
| Minimal | 1,957 | 1,058 | 1,056 | 361 / 14 / 0 |

The executed inputs used 54.1% and 54.2% fewer tokens respectively.
Whitespace accounts for part of the difference. With one space between
tokens and a final newline, the reduction was 14.7% on both tokenizers.
These measurements exclude compiler source, prompts, agent traces and
proof generation.

## Reproduction

The hosted job checked the local proof modules against a digest-verified
[prior build of the upstream proof dependencies](https://github.com/wavect/semaprax/actions/runs/50552410901).
The [manual workflow](../.github/workflows/opt-packed.yml) rebuilds the
pinned upstream sources. It rejects unexpected theorem inventories and
axioms, compares the deterministic record and recalculates the timing
statistics from raw samples. Fresh wall times are allowed to vary. The
[previous review](RATTLE-ELEVENTH-REVIEW.md) documents the provenance
of the Rattle CLI build and executable model.

To check the published observations without launching a guest, run the
commands below from the repository root. The final command requires
the pinned tokenizer vocabularies in the offline cache.

```sh
cd benchmarks/cross-language-v1/repair_context
python3 -B -m unittest test_packed_metrics
python3 -B packed_evidence.py
python3 -B packed_tokens.py | cmp - ../../../proofs/postfix/packed-tokens.json
```
