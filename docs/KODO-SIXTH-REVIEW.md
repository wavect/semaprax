# Kōdo review 6 | Native programs, audit scope and repair evidence

Status: Comparative review.

Audience: compiler and developer tooling contributors.

[Upstream source](https://github.com/rfunix/kodo/tree/a39961b478b0b7999ef19307e6844f2fc1f9c81a) · [Previous review](KODO-FIFTH-REVIEW.md) · [Draft PR](https://github.com/wavect/semaprax/pull/1022)

The upstream revision remained `a39961b`. Discussions about
[agent skills](https://github.com/rfunix/kodo/issues/57),
[resolver extensibility](https://github.com/rfunix/kodo/issues/41) and
[agent handoff](https://github.com/rfunix/kodo/issues/35) were open
at inspection. There were no open PRs. The handoff question is especially
useful here. A second agent needs to know which bytes the editor inspected,
which declarations the audit covered and whether a repair kept the original
obligation. This pass also revisits the two tasks where the previous matched
SEMAPRAX programs cost more tokens.

## Native programs on identical inputs

Kōdo's [runner](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/bench/vericoding/run.sh#L33-L68)
uses program output to check solutions. A length alone cannot reveal an
incorrect swap or a missing value replaced by a duplicate. We separated
the requested output for source measurement from a full sequence check.

The [new run](../benchmarks/cross-language-v1/kodo/collection_alternatives/local-rematch.json)
rebuilt and ran both languages on four inputs per task. The first eight tasks
use the previous exact sources. Each row sums four complete, independently
tokenized programs including their input and output drivers. The two
vocabularies are cl100k_base and o200k_base from tiktoken 0.12.0. Both
gave the same SEMAPRAX total for every task.

| Task | Kōdo cl100k | Kōdo o200k | SEMAPRAX on each |
| --- | ---: | ---: | ---: |
| Sum | 607 | 607 | 586 |
| Minimum | 783 | 783 | 658 |
| Maximum | 783 | 783 | 658 |
| Linear search | 720 | 716 | 647 |
| Count positive | 643 | 639 | 593 |
| Running maximum | 450 | 446 | 312 |
| Safe indexing | 435 | 435 | 289 |
| Binary search | 964 | 960 | 796 |
| Bubble sort | 1,326 | 1,321 | 1,264 |
| Merge | 1,382 | 1,382 | 1,162 |
| **Total** | **8,093** | **8,072** | **6,965** |

SEMAPRAX used 13.9% and 13.7% fewer tokens than Kōdo here. Its own
[previous total](../benchmarks/cross-language-v1/kodo/local-matched.json) was 7,307.
The 342-token reduction came entirely from two fixture edits. Driver
formatting, input selection and idioms affect this comparison. It measures
source size on these tasks. It cannot establish generation success,
execution speed, a production correctness proof or a language-wide ranking.

Thirty-nine pairs agreed exactly. When searching for `1` in `[1,1,1]`,
Kōdo returned index 1 and SEMAPRAX returned 0. The comparison accepts a
Kōdo index only when it is in range and contains the target. SEMAPRAX must
still return the first match. A consumer requiring the first match should
treat the two results as different.

### What changed in the two collection programs

- [Bubble sort](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/bench/vericoding/solutions/v019.ko)
  prompted a [descending bound](../benchmarks/cross-language-v1/kodo/collection_alternatives/v019.spx).
  Index `j` starts at 1. Comparing the previous and current values avoids
  subtracting one from an empty length. Equal values do not swap. Two
  explicit owner updates remain. Nesting them produced `SPX-U105`,
  `SPX-T252` and `SPX-O107` in the retained negative control. The four
  complete programs fell from 1,334 to 1,264 tokens.
- [Merge](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/bench/vericoding/solutions/v020.ko)
  prompted a [single merge loop](../benchmarks/cross-language-v1/kodo/collection_alternatives/v020.spx).
  An exhausted right side selects the left immediately. Otherwise only a
  nonempty left side reaches the comparison, and ties select the left.
  Exact capacity and the checked result-length contract remain. The four
  programs fell from 1,434 to 1,162 tokens.

The matched drivers request the length for these two tasks.
[Additional observations](../benchmarks/cross-language-v1/kodo/collection_alternatives/local.json)
cover eight inputs per algorithm, with 31 length and element observations
for sort and 35 for merge. Kōdo native, SEMAPRAX native and the checked
interpreter matched the independent expectations. Equal integers cannot
demonstrate stability by themselves. Tie handling follows from the source.
[Reproduction instructions](../benchmarks/cross-language-v1/kodo/collection_alternatives/README.md)
keep earlier receipts intact. OPT #1203–1205 and #1210.

## What a successful audit covers

Kōdo [inventories functions](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodoc/src/audit.rs#L62-L111)
and its [presence rule](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodoc/src/audit.rs#L355-L369)
admits a precondition alone. In [six live controls](../benchmarks/cross-language-v1/kodo/policy_comparison/README.md#whole-module-control)
both module audits found missing clauses on an isolated function and in a
disconnected recursive pair. A root-only audit correctly passed both.
All three accepted `ensures true`. Use a stronger rule for meaningful
postconditions and separate verification for their truth.

[Module coverage](../scripts/graph_review/README.md#module-wide-policy-and-change-review)
records disconnected functions with null paths, cycles, body changes and
clause changes. A literal body is an observation. A constant can be intentional.
Unsupported templates or instances leave the inventory incomplete.
The full module responses cost 4,024/4,097 tokens against 1,697/1,697 for
Kōdo. Use bounded summaries for triage at 692/691 tokens over six responses,
then replay full evidence for details. OPT #1200–1202 and #1206.

## From an example failure to a candidate repair

Kōdo's [test generator](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodoc/src/commands/generate_tests.rs#L122-L178)
produced a short starting point for the identity fixture. Its two test
blocks had two TODOs and no executable assertion. The
[measured replay](../benchmarks/cross-language-v1/kodo/property_comparison/README.md#test-scaffolding-and-executed-replay)
cost more tokens but supplied an observed input, a failure and a second run.
[Regression replay](../scripts/graph_review/REGRESSION.md) regenerated the
receipt, observed a failed postcondition at 101 and checked a return of 101
on the candidate. A changed helper two calls below a predicate also changed
the guarded interface. This closes a way to make a test pass by weakening
its predicate. One input cannot establish general correctness. OPT #1207–1209.

## Unsaved authoring

Kōdo's [open-document store](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodo_lsp/src/lib.rs#L75-L92)
and [formatting route](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodo_lsp/src/lib.rs#L366-L392)
support work before a save. SEMAPRAX now accepts a bounded
[stdin snapshot](CANONICAL-COMMENTS-V1.md#unsaved-standalone-editor-buffers)
for a verified query or a comment-preserving format preview. The VS Code
host exercised outlines, declaration hover and formatting on a modified
standalone file, including UTF-16 positioning, stale responses and unchanged
disk bytes. This is a one-shot operation. It lacks a persistent language
server's shared state and does not provide unsaved Project overlays.
OPT #1197–1199.

All measurements here are local. Checks were focused and serial. The full
quality gate and cross-host replication were excluded.
