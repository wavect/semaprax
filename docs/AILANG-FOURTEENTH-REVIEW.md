# AILANG XIV — navigating unsaved imports

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: language designers and benchmark maintainers.

On the two-module fixture, SEMAPRAX found the provider, import alias and
both calls after a coordinated rename. AILANG v1.1.0 returned the old call
ranges until a fresh start. The cost depends heavily on how the client
identifies files. With full file URIs the SEMAPRAX exchange used **more**
tokens. Short opaque document keys reduced its own traffic by about 43%.
This is a local editor experiment on a checked subset of both languages.

[Reproduction](../benchmarks/cross-language-v1/ailang/modules/README.md) · [Editor setup](../scripts/editor_lsp/README.md#explicit-module-groups) · [Inventory and compact CLI](EDITOR-CALL-SITES-V1.md#explicit-module-group-inventory)

## What changed upstream

The review began at [11f45ad](https://github.com/sunholo-data/ailang/tree/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd)
with 75 open items. During the review, [PR #2852](https://github.com/sunholo-data/ailang/pull/2852)
merged as [c7a31ef](https://github.com/sunholo-data/ailang/commit/c7a31ef09a0e2afaf5661e3dd98534db804cd650).
The new snapshot had 66 open items, including two PRs. The 60 changed
files include compiler and pipeline changes and no edits under `internal/lsp`.
I kept the executable pinned to the [v1.1.0 release](https://github.com/sunholo-data/ailang/releases/tag/v1.1.0)
on darwin/arm64. The results below apply to that binary only.

Four lessons from the [merged changes](https://github.com/sunholo-data/ailang/blob/c7a31ef09a0e2afaf5661e3dd98534db804cd650/changelogs/unreleased/2026-12-20-v1-2-0-wave4-p2-bugs.md)
and the remaining queue informed the design.

- Constructor keys and nominal type lookups needed unambiguous owner
  information ([#2379](https://github.com/sunholo-data/ailang/issues/2379), [#2301](https://github.com/sunholo-data/ailang/issues/2301)). A provider ID, document slot and
  spelling are three distinct facts. The local name alone cannot identify
  a cross-file call. The same issue arises with selective REPL imports
  ([#2535](https://github.com/sunholo-data/ailang/issues/2535)). A local namesake and an imported alias share a test here.
- The formatter fixes ([#2541](https://github.com/sunholo-data/ailang/issues/2541)) matter to tools that report source
  positions. SEMAPRAX uses canonical bytes for verification and maps names
  back to submitted bytes. A comment containing a fake call and a multibyte
  character precedes the real names in the compiler regression.
- The nesting fixes ([#2361](https://github.com/sunholo-data/ailang/issues/2361)) and open-record contracts ([#2334](https://github.com/sunholo-data/ailang/issues/2334))
  illustrate separate costs of repeated traversal and reused inference
  state. Bound group input and response size, retain results only for an
  exact snapshot, and compare warm answers with a new process. The
  upstream performance figures were not independently reproduced here.
- [PR #2828](https://github.com/sunholo-data/ailang/pull/2828) studies the
  interaction of models, harnesses and languages. [PR #2849](https://github.com/sunholo-data/ailang/pull/2849)
  discusses CI and triage. To separate language behavior from the client,
  record executable hashes, physical frames, source identity and fresh
  controls. Keep the missing-provider check separate from editor timing.
  [#2618](https://github.com/sunholo-data/ailang/issues/2618) also motivates distinguishing incomplete groups from semantic
  refusal. The current two group diagnostics still lack the compiler's
  detailed cause.

## Why cross-file results can disagree

The development [definition handler](https://github.com/sunholo-data/ailang/blob/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd/internal/lsp/definition.go#L30-L96)
looks up a cursor identifier, runs the pipeline, checks the local file,
reads candidate exported providers from disk, then tries standard library
imports. The [references handler](https://github.com/sunholo-data/ailang/blob/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd/internal/lsp/references.go#L35-L110)
searches open document indexes for a matching spelling and can add
declarations. The [index cache](https://github.com/sunholo-data/ailang/blob/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd/internal/lsp/index.go#L205-L226)
uses paths. [Document synchronization](https://github.com/sunholo-data/ailang/blob/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd/internal/lsp/document_sync.go#L12-L74)
stores full changes and publishes on open and save. These paths can see
different source versions. A stale position index is consistent with the
observations below. The experiment cannot identify the exact internal cause
of a release result.

SEMAPRAX takes the ordered set of open texts from a client that opts in.
It issues one bounded request to the workspace verifier, then uses the
resolved target identity for every edge. Changing either member invalidates
the entire result. A hierarchy continuation binds document keys, versions,
open epochs and source digests. A close followed by identical text and an
identical version still invalidates it. Unrelated standalone documents
remain independent. Clients never grant filesystem access through URIs.

## What both servers returned

The [import control](../benchmarks/cross-language-v1/ailang/modules/imports.json) checked AILANG's provider
and consumer together, first with `score` and then with `estimate`.
Both checks succeeded. Removing the provider in two fresh directories
produced exit 1 each time. The [driver](../benchmarks/cross-language-v1/ailang/modules/measure.py) queries
the first of two calls, twice per method and phase. AILANG gets actual
files on disk. A separate history sends changes without saving either file.
SEMAPRAX receives only open-buffer text and keeps `lib.score` stable.
The short-key control changes just the SEMAPRAX URIs.

Each cell counts exact document and range matches. The common reference
set is the declaration and two uses. SEMAPRAX also promises a separate
import-alias location, which is checked in its own denominator.

| Server and state | Definition | References | Unexpected reference ranges |
| --- | ---: | ---: | ---: |
| AILANG initial | 0/1 | 3/3 | 0 |
| AILANG changed and saved | 0/1 | 0/3 | 2 |
| AILANG changed without saving | 0/1 | 0/3 | 2 |
| AILANG fresh final | 0/1 | 3/3 | 0 |
| SEMAPRAX initial | 1/1 | 4/4 | 0 |
| SEMAPRAX changed, either key style | 1/1 | 4/4 | 0 |
| SEMAPRAX fresh final | 1/1 | 4/4 | 0 |

In both AILANG edit histories the unexpected results were the original
five-character consumer ranges on zero-based line 2 at columns [33,38)
and [44,49). A fresh server found the longer names. AILANG sent no
diagnostic errors. SEMAPRAX sent one pending notification, two clean
publications at completion and one per accepted change. Suppressing the
unchanged peer avoided two redundant publications during the two edits.
Tests also exercise malformed changes, close, reopen and recovery.

## Cost and latency

The [first capture](../benchmarks/cross-language-v1/ailang/modules/local.json) and [independent repeat](../benchmarks/cross-language-v1/ailang/modules/replay.json)
agree on all recorded non-timing fields. These totals count headers and
JSON in both directions from initialize through exit. Each row includes
eight editor queries. Tokenizers count each frame separately.

| Edited session | Bytes | cl100k_base | o200k_base |
| --- | ---: | ---: | ---: |
| AILANG, file URIs, saves with text | 9,245 | 2,725 | 2,746 |
| AILANG, file URIs, no saves | 8,060 | 2,382 | 2,405 |
| SEMAPRAX, file URIs | 12,139 | 3,561 | 3,583 |
| SEMAPRAX, `mem:p` and `mem:c` | 7,055 | 2,015 | 2,037 |

The file URI comparison favors AILANG on transport size. SEMAPRAX returns
more locations, and every LSP location repeats a URI. The short-key
experiment isolates a client choice. File path lengths vary by machine
and the short-key result is no general cross-language speed or cost ratio.

The first post-edit definition query took a median 0.170 and 0.203 ms
on SEMAPRAX across the two captures, and 19.630 and 20.431 ms in AILANG's
saved history. SEMAPRAX paid for verification at edit time. AILANG's
second reference query took 0.154 and 0.134 ms versus SEMAPRAX's 0.147
and 0.148 ms. Those answers differed in correctness. Each median uses
four local samples. Transport, cache state and scheduling matter.

The [paired startup control](../benchmarks/cross-language-v1/ailang/modules/startup.json) and its
[repeat](../benchmarks/cross-language-v1/ailang/modules/startup-replay.json) reuse one compiler and compare
six alternating pairs against editor revision `8c9b4a556`. Median first
diagnostics were 46.35 versus 46.09 ms and 45.90 versus 46.17 ms
(current versus prior). The direction reversed. All 32 standalone
diagnostic frames agreed. The full-text and cached-save AILANG medians
were 53.36 and 52.04 ms in the first capture, 52.86 and 52.12 ms in the
second. The startup workload covers standalone launch. Cold module compilation remains unmeasured.

### Agent context

The [context trial](../benchmarks/cross-language-v1/ailang/modules/costs.json) selects `lib.score`, its
caller, the `compute` alias and both uses. Full SHA-256 bindings use
unpadded base64url in the compact output. The same LF-terminated input
is charged once per route. Each column gives bytes / cl100k / o200k.

| Functions | Request | Compiler inventory | Compact selection |
| ---: | ---: | ---: | ---: |
| 2 | 222 / 71 / 71 | 606 / 199 / 203 | 336 / 176 / 169 |
| 34 | 1,632 / 679 / 679 | 3,691 / 1,294 / 1,298 | 336 / 175 / 171 |

With 32 unrelated declarations, output tokens fell by 86.5% and 86.8%.
Including the input brings the savings to 56.7% and 57.0%. The adapter
still processes the full compiler reply locally. The small example saves
only 23 and 34 output tokens. This comparison measures SEMAPRAX projections
and says nothing about model task success.

## Delivery and limits

| Work | OPT issues |
| --- | --- |
| In-memory verification, original name spans and editor framing | [#1498](https://github.com/wavect/semaprax/issues/1498), [#1499](https://github.com/wavect/semaprax/issues/1499), [#1500](https://github.com/wavect/semaprax/issues/1500) |
| Receipt validation, navigation, hierarchy and symbols | [#1501](https://github.com/wavect/semaprax/issues/1501), [#1502](https://github.com/wavect/semaprax/issues/1502), [#1503](https://github.com/wavect/semaprax/issues/1503), [#1504](https://github.com/wavect/semaprax/issues/1504) |
| Explicit membership, readiness, live recovery and publication suppression | [#1505](https://github.com/wavect/semaprax/issues/1505), [#1506](https://github.com/wavect/semaprax/issues/1506), [#1507](https://github.com/wavect/semaprax/issues/1507), [#1511](https://github.com/wavect/semaprax/issues/1511) |
| Compact context and measured costs | [#1508](https://github.com/wavect/semaprax/issues/1508), [#1510](https://github.com/wavect/semaprax/issues/1510) |
| Live comparison, launch, evidence and review | [#1509](https://github.com/wavect/semaprax/issues/1509), [#1512](https://github.com/wavect/semaprax/issues/1512), [#1513](https://github.com/wavect/semaprax/issues/1513), [#1514](https://github.com/wavect/semaprax/issues/1514) |

Focused verification covered seven compiler session tests, 33 editor-buffer
tests, 79 editor tests and 12 comparison controls. The full quality gate
was excluded. The group supports 2–16 buffers totaling 256 KiB, explicit
nongeneric functions, function imports and direct calls. It does not
discover projects, navigate indirect calls, apply edits across files or
provide full group diagnostic details. Each group change rechecks the
whole set. These measurements cover one host and two small source shapes.
They establish no broader backend, language or production readiness claim.
