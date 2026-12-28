# AILANG review XI | Feedback before saving

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: language designers and benchmark maintainers.

20 December 2026 · [Review X](AILANG-TENTH-REVIEW.md) · [Draft PR #1022](https://github.com/wavect/semaprax/pull/1022) · [#1452](https://github.com/wavect/semaprax/issues/1452)

Review X compared a persistent SEMAPRAX process with a fresh AILANG command
on every edit. This time both language servers stayed alive for each
32-state history. On this host the median subsequent response took **1.21 ms**
for SEMAPRAX incremental edits and **26.12 ms** for the AILANG save variant
that sent less text. That AILANG variant gave the earliest first response.

[Set up the SEMAPRAX server](../scripts/editor_lsp/README.md) for standalone
buffers or [reproduce the comparison](../benchmarks/cross-language-v1/ailang/editor/README.md).

## What the clients actually request

[#1446](https://github.com/wavect/semaprax/issues/1446) · [#1447](https://github.com/wavect/semaprax/issues/1447) · [#1448](https://github.com/wavect/semaprax/issues/1448) · [#1454](https://github.com/wavect/semaprax/issues/1454)

The [AILANG server](https://github.com/sunholo-data/ailang/blob/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd/internal/lsp/server.go#L101-L128) advertises
full synchronization and asks for text on save. Its
[document handler](https://github.com/sunholo-data/ailang/blob/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd/internal/lsp/document_sync.go#L10-L58)
checks on open, holds changed text and checks again on save. We measured
both the advertised save and a second save without duplicate text. In both
cases we wrote the matching file before the update interval. An initial
attempt to open `file:///probe.ail` without that file produced a module
loading diagnostic. All measured runs used real temporary paths. AILANG
also emitted a temporary-path module warning on stderr. The harness
verifies the exact warning and accounts for it separately.

The SEMAPRAX adapter receives a complete initial document. Later it gets
either the full replacement or four changes in descending offset order,
one for each occurrence of a renamed function and one for the argument.
Both operate on the unsaved buffer. The original file must remain unchanged.
Each check processes the complete reconstructed module. Incremental text
delivery does not imply incremental type inference.

Both histories are pinned to the [earlier 32 states](../benchmarks/cross-language-v1/ailang/feedback/local.json).
Every other state passes a Boolean to an integer parameter. We required
the correct failed call in each AILANG error, exact diagnostic agreement
between the two delivery modes within each language, and byte equality
between projected SEMAPRAX replies and independent standalone checks.

## Latency on one host

The [first receipt](../benchmarks/cross-language-v1/ailang/editor/local.json) and [repeat](../benchmarks/cross-language-v1/ailang/editor/replay.json)
each contain four rotated passes per variant. Each table entry gives the
first measurement followed by the repeat. Times are milliseconds.

| Server and input | First result | Subsequent median | Entire process |
| --- | ---: | ---: | ---: |
| AILANG full change and save text | 53.84 / 53.02 | 26.31 / 26.39 | 911.74 / 938.58 |
| AILANG full change, save without text | 38.13 / 37.90 | 26.12 / 26.34 | 874.95 / 884.08 |
| SEMAPRAX full replacement | 48.43 / 48.20 | 1.21 / 1.23 | 156.01 / 155.35 |
| SEMAPRAX four ranged edits | 40.54 / 40.77 | 1.21 / 1.21 | 149.32 / 149.12 |

First result includes launch, initialization and open. The warm median uses
all 124 remaining intervals per variant and run. The client waits for a
complete publication before starting the next change. Entire process time
includes intermediate file handling, validation and shutdown. An interval
ends when the complete message is decoded. These are local observations
on different compiler builds and trigger models. First messages within a
language are identical across edit variants. Differences in their first
timings cannot be attributed to an edit that has yet to occur.

[#1453](https://github.com/wavect/semaprax/issues/1453)

A [separate startup experiment](../benchmarks/cross-language-v1/ailang/editor/startup.json) alternated the
[first implementation](https://github.com/wavect/semaprax/tree/ceb6cca72/scripts/editor_lsp)
and the revised server six times apiece. Deferring optional imports, using
Python without site initialization and starting the compiler while loading
the protocol together reduced the median from 52.79 to 40.54 ms. The same
32 publications had to match in every run. Use `--prewarm` for an active
editing session. Omit it when the editor frequently starts a server without
opening a document.

## Where the tokens go

[#1449](https://github.com/wavect/semaprax/issues/1449) · [#1450](https://github.com/wavect/semaprax/issues/1450) · [#1451](https://github.com/wavect/semaprax/issues/1451)

Each total counts both directions, including Content-Length framing,
initialization and shutdown. Both tokenizers were pinned to the previous
vocabularies. The final column is a sensitivity check on JSON bodies with
the temporary directory removed after the measurement.

| Delivery | Framed bytes | o200k_base | cl100k_base | Short path, body only, o200k |
| --- | ---: | ---: | ---: | ---: |
| AILANG with save text | 107,550 | 36,794 | 36,731 | 31,474 |
| AILANG without save text | 71,538 | 23,604 | 23,572 | 18,315 |
| SEMAPRAX full replacement | 70,409 | 28,465 | 28,464 | 25,645 |
| SEMAPRAX incremental | 36,929 | 11,369 | 11,368 | 8,580 |

Sending full SEMAPRAX replacements costs more tokens than the smaller
AILANG variant, even though it uses fewer bytes. Ranged changes avoid
retransmitting 32 unchanged declarations. Local IPC normally never reaches
a model. A client already holding the source, URI and version can use
[the brief projection](../scripts/editor_lsp/projection.py) for diagnostic
feedback. The 32 SEMAPRAX publications cost 4,384 o200k tokens on the wire
and 592 as separate brief replies. The compact form retains severity,
code, byte span and message. It omits help, identity and transport metadata.
A clean publication has a version and no diagnostic rows. It cannot serve as
a receipt for source bytes.

The [verification script](../benchmarks/cross-language-v1/ailang/editor/verify.py) checks complete ordered
wire hashes, all source histories, tool and vocabulary bindings and the
timing summaries. A changed path affects the wire. Repeating the benchmark
on another machine requires retaining that machine's own observations.

## Diagnostics, changes and repairs

[#1437](https://github.com/wavect/semaprax/issues/1437) · [#1438](https://github.com/wavect/semaprax/issues/1438) · [#1439](https://github.com/wavect/semaprax/issues/1439) · [#1440](https://github.com/wavect/semaprax/issues/1440) · [#1441](https://github.com/wavect/semaprax/issues/1441) · [#1442](https://github.com/wavect/semaprax/issues/1442) · [#1443](https://github.com/wavect/semaprax/issues/1443) · [#1444](https://github.com/wavect/semaprax/issues/1444) · [#1445](https://github.com/wavect/semaprax/issues/1445)

[AILANG issue 2618](https://github.com/sunholo-data/ailang/issues/2618)
reports opaque type errors. In the first failing state the pinned release
identified the call in the message but highlighted line 0, characters 0–1.
SEMAPRAX's `SPX-T205` highlighted line 34, characters 42–46, exactly `true`.
SEMAPRAX included the current document version in all 32 publications.
The measured AILANG notifications omitted the version. These results concern
this fixture and build. AILANG's [diagnostic converter](https://github.com/sunholo-data/ailang/blob/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd/internal/lsp/diagnostics.go#L109-L154)
also has paths for structured errors with real spans.

The new adapter checks the digest of each compiler request. A malformed
newer change blocks relative edits until a complete replacement or reopen.
A stale version cannot displace the current source. UTF-16 and UTF-8 positions
map to compiler bytes without splitting a scalar or CRLF. A checked action
requires a matching diagnostic and returns versioned edits for the entire
verified candidate. The client decides whether to apply it. The
[worker tests](../scripts/editor_lsp/test_worker.py) also exercise 66 real
checks, session rotation, malformed replies, timeout and aggregate exit.

## Editor coverage and new upstream work

[#1455](https://github.com/wavect/semaprax/issues/1455) · [#1456](https://github.com/wavect/semaprax/issues/1456) · [#1457](https://github.com/wavect/semaprax/issues/1457) · [#1458](https://github.com/wavect/semaprax/issues/1458) · [#1459](https://github.com/wavect/semaprax/issues/1459) · [#1460](https://github.com/wavect/semaprax/issues/1460)

AILANG's [outline](https://github.com/sunholo-data/ailang/blob/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd/internal/lsp/symbols.go) covers a broader range
of declaration kinds. SEMAPRAX exposes function symbols, hover with
persistent identity and use count, definitions, references, prepare-rename
and checked rename within the [direct-call profile](EDITOR-CALL-SITES-V1.md).
The server has no workspace index or cross-file navigation. Formatting and
quick fixes use the compiler's existing projections. Unsupported shapes
yield no proposed edit. No handler opens a URI as a path or writes source.

The [development revision](https://github.com/sunholo-data/ailang/tree/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd)
remained unchanged during the review. The open list grew from 74 to 75
items. [PR #2828](https://github.com/sunholo-data/ailang/pull/2828/files)
and [PR #2849](https://github.com/sunholo-data/ailang/pull/2849) remained
open. The new [PR #2852](https://github.com/sunholo-data/ailang/pull/2852/files)
proposes changes to formatting, deep expressions, diagnostics, type
inference and other compiler behavior. We tested the
[v1.1.0 release](https://github.com/sunholo-data/ailang/releases/tag/v1.1.0)
and treated the proposed changes as a source of test cases.

- A [live formatting regression](../scripts/editor_lsp/test_comment_formats.py)
  preserved every unique comment in a CRLF module with records, variants
  and a footer, including Unicode. Formatting twice produced no further
  edits. The verified revision stayed identical.
- A [live condition regression](../scripts/editor_lsp/test_conditions.py)
  accepted 1,024 lazy operands, diagnosed 1,025, located both an invalid
  condition and an integer passed to a Boolean parameter, and recovered in
  the same session. This tests the SEMAPRAX condition bound. AILANG's
  reported concatenation and nested-record workloads exercise other paths.

The focused run covered 35 editor tests, five benchmark controls, two
four-variant measurements and the separate startup comparison. The full
gate and equivalent routes were excluded.
