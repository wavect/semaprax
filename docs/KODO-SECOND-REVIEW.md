# Native Kōdo comparison and lossless source transport

Status: Comparative review.

Audience: compiler and developer tooling contributors.

20 December 2026 · [First review](KODO-FIRST-REVIEW.md) · [Native replay](../benchmarks/cross-language-v1/kodo/NATIVE.md) · [Source packets](../benchmarks/cross-language-v1/kodo/SOURCE-PACKET.md)

Both native toolchains reproduced the original examples for all 20 tasks.
A separate square-root probe found five inputs where the pinned Kōdo
solution returns the wrong floor. SEMAPRAX produced the expected floor on
all 13 probes. This finding concerns the submitted algorithm. The native
Kōdo compiler produced the same two counterexamples that the first review
predicted from the recurrence.

## What we compared

The [upstream commit](https://github.com/rfunix/kodo/tree/a39961b478b0b7999ef19307e6844f2fc1f9c81a)
was unchanged. The open discussions still concerned [agent communication](https://github.com/rfunix/kodo/issues/35),
[intent plugins](https://github.com/rfunix/kodo/issues/41) and [agent skills](https://github.com/rfunix/kodo/issues/57).
There were no open PRs at the recheck. This pass concentrated on what a
second tool can reproduce from the compiler, source and results.

1. [Native Kōdo](../benchmarks/cross-language-v1/kodo/local-baseline.json)
   used the default Cranelift backend, the upstream runtime archive and
   the 20 unmodified solution blobs. Each program built and exited zero,
   emitted no stderr and matched the exact expected stdout including LF.
2. The SEMAPRAX interpreter executed [55 scalar calls](../benchmarks/cross-language-v1/kodo/local-check.json)
   and [40 collection or running-maximum cases](../benchmarks/cross-language-v1/kodo/local-collections.json).
   These include 44 prompt vectors plus 51 additional examples. The
   [offline audit](../benchmarks/cross-language-v1/kodo/local-audit.json)
   verifies object hashes, compiler identity, ordered tasks and values
   against separate Python oracles.
3. [Native SEMAPRAX](../benchmarks/cross-language-v1/kodo/local-native-prompts.json)
   compiled 57 observations. All 54 integers across the original 44 vectors
   agreed with Kōdo and the interpreter. Three further invocations checked
   returned sequence lengths. These programs publish one observed i64
   each. Kōdo prints several values per process. Matching these values
   establishes agreement on examples only.

### Why test the supplied solutions beyond the task runner?

Kōdo's [v010 task](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/bench/vericoding/tasks/v010-int-sqrt.json)
uses 0, 9 and 144. Its [solution](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/bench/vericoding/solutions/v010.ko)
stops after ten integer Newton iterations and checks the sign. Small
inputs can oscillate. A large input can still be far above its root.
The [SEMAPRAX implementation](../benchmarks/cross-language-v1/kodo/v010.spx)
continues while the estimate is above the floor, then checks both floor
inequalities using division. These are all mismatches in the
[13 native probes](../benchmarks/cross-language-v1/kodo/local-floor.json).

| Input | Kōdo solution | SEMAPRAX and Python integer oracle |
| ---: | ---: | ---: |
| 24 | 5 | 4 |
| 999,999 | 1,033 | 999 |
| 1,000,000 | 1,033 | 1,000 |
| 1,000,001 | 1,033 | 1,000 |
| 9,223,372,036,854,775,807 | 4,503,599,627,371,177 | 3,037,000,499 |

Only entrypoints changed in this comparison. The algorithms retained their
own contracts. Probes were chosen around known weaknesses, so 8/13 is
not an estimate of correctness on random inputs. A failure to compile
or an unrelated runtime error would have failed the experiment.

### Collection behavior

The [collection harness](../benchmarks/cross-language-v1/kodo/collections_spx/README.md)
builds real Vec inputs. It checks reductions, first-match search, sign
counts, running maximum, bounded indexing, binary search, bubble sort and
sorted merge. Length alone permits a sort that returns the original vector.
The harness checks every returned value against an independent oracle,
including duplicates, unequal lengths, negative values and empty inputs
where admitted. Binary search assumes sorted input and returns the first
match. The merge inputs must also be sorted.

Kōdo can express a [length postcondition on the returned list](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/bench/vericoding/solutions/v020.ko).
At [the reviewed revision](https://github.com/wavect/semaprax/tree/eee046f0521b79798385a8c7108961fbb300d672/benchmarks/cross-language-v1/kodo), SEMAPRAX's Vec borrowing rules rejected this direct use of `result`
with `SPX-O118`. The two ports pass the completed vector through a checked
identity function before returning it. Its precondition verifies length
on a named carrier. A deliberately wrong length triggers a precondition
failure. The [subsequent review](KODO-THIRD-REVIEW.md) replaces this helper with a direct length postcondition and reruns the examples.

## Native costs on this machine

The [paired measurements](../benchmarks/cross-language-v1/kodo/local-latency.json)
use the first prompt for each scalar task, one printed integer per process,
alternating which language runs first. The default local SEMAPRAX native
route uses C11 and Clang. Each task had one fresh build per language, a
checked warm-up and seven checked launches per binary. The table gives
medians across ten tasks. Launch figures use the median within each task
before taking the median across tasks.

| Local measure | Kōdo | SEMAPRAX |
| --- | ---: | ---: |
| Build including link | 700.97 ms | 437.23 ms |
| Warm process including output | 5.73 ms | 2.89 ms |
| Executable size | 22,924,248 bytes | 33,432 bytes |

The [Kōdo linker](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodoc/src/commands/common.rs#L279-L303)
force-loads the runtime on macOS, including indirect concurrency support.
That choice matters when comparing tiny executables. These figures reflect
one Apple Silicon host, locally built development compilers and small
constant-input programs. Process startup, linking, library selection and
possible constant folding affect the results. No isolated throughput,
LLVM release-mode, multicore, cross-host or general speed claim follows.

## How much exact source can be shared?

Kōdo's [agent annotation path](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodo_mcp/src/tools.rs#L531-L625)
can send function text to the agent. The previous SEMAPRAX brief supported
triage but omitted the algorithms. The new [source packet](../benchmarks/cross-language-v1/kodo/source_packet.py)
factors out repeated module and entrypoint text. Raw rows preserve unusual
layouts. The decoder recovers ordered names and all original bytes. Both
packet forms carry the same length-framed batch digest. A matching digest
grants no permission to edit files or execute code.

The [token receipt](../benchmarks/cross-language-v1/kodo/local-source.json)
covers all ten scalar files with tiktoken 0.12.0. Decoding preserved their
bytes, canonical formatting and exact compiler graph. The key is the
description a fresh context needs to understand its wire format.

| Ten files | cl100k_base | o200k_base |
| --- | ---: | ---: |
| Plain canonical source only | 1,143 | 1,143 |
| Raw JSON packet, client knows format | 1,427 | 1,436 |
| Shared layout, client knows format | 1,128 | 1,139 |
| Raw JSON batch including key | 1,515 | 1,524 |
| Shared layout batch including key | 1,300 | 1,312 |
| Raw JSON in ten fresh contexts | 2,838 | 2,838 |
| Shared layout in ten fresh contexts | 3,379 | 3,391 |

Sharing the decoder once saved about 14% against equally framed raw
transport. Plain text was still cheaper when names, integrity and the
decoder had to be supplied from scratch. For unrelated single-file requests
use raw text or raw rows. For an installed client or a retained batch,
the shared layout saves tokens without removing code. The underlying
algorithm-only gap remains 857 SEMAPRAX tokens versus 658 Kōdo tokens in
the first review. Compression does not shorten the language syntax.

## Diagnostics during edits

Kōdo's [LSP publication](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodo_lsp/src/lib.rs#L85-L93)
passes no version to this diagnostic call. A related SEMAPRAX race involved
source files closed in the editor. The [adapter](../editors/vscode/extension.js)
now retains the previous standalone diagnostics when the saved bytes or
open document identity differ across a check. Other subjects can still
contribute diagnostics for the same file. A before/after comparison does
not detect every transient change. Project members keep their existing
open-document checks.

The 32 focused Node tests passed. A separate local VS Code development
host exercised real compiler output, an external rewrite, overlapping
contributions and clean publication. This was a targeted development
host run. The complete installed VSIX suite and full quality gate were
excluded.

## Tracking

- [#1150](https://github.com/wavect/semaprax/issues/1150), [#1151](https://github.com/wavect/semaprax/issues/1151) and [#1152](https://github.com/wavect/semaprax/issues/1152) cover direct execution, counterexamples and timing.
- [#1153](https://github.com/wavect/semaprax/issues/1153) covers the editor race.
- [#1154](https://github.com/wavect/semaprax/issues/1154) and [#1155](https://github.com/wavect/semaprax/issues/1155) cover reversible source and exact cost.
- [#1156](https://github.com/wavect/semaprax/issues/1156), [#1157](https://github.com/wavect/semaprax/issues/1157), [#1158](https://github.com/wavect/semaprax/issues/1158) and [#1159](https://github.com/wavect/semaprax/issues/1159) cover collection inputs, sequence results, receipt audit and native prompt parity.
