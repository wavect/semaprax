# AILANG review XII | Finding the right declaration

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: language designers and benchmark maintainers.

20 December 2026 · [Review XI](AILANG-ELEVENTH-REVIEW.md) · [Draft PR #1022](https://github.com/wavect/semaprax/pull/1022) · [#1477](https://github.com/wavect/semaprax/issues/1477)

Given a record, a variant and two functions, can an editor find each
declaration, select the right bytes and repeat that operation cheaply after
a rename? In two local runs SEMAPRAX returned all eight requested symbols
with correct name ranges. AILANG returned six symbols with five exact
selections. AILANG used fewer tokens for both the original source and the
standard editor response. SEMAPRAX's new compact response retained all
eight identities in 197–200 tokens on the first state.

## Where the difference comes from

The [upstream outline provider](https://github.com/sunholo-data/ailang/blob/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd/internal/lsp/symbols.go#L22-L120)
parses open text, emits functions first, then types and type classes.
It classifies records and variants as classes and explicitly descends into
algebraic constructors. It does not emit individual record fields on this
path. Function, type and constructor symbols use one range for both the
declaration and its name. The provider tries to relocate names from parser
positions. [Definition lookup](https://github.com/sunholo-data/ailang/blob/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd/internal/lsp/definition.go)
also handles identifiers from imports, an advantage over a standalone buffer.

In `type Choice = Ready | Done`, AILANG v1.1.0 returned columns [20,25)
for `Ready`, selecting `| Don`. The correct zero-based range is [14,19).
`Done` was correct. The finding is tied to these bytes and binary. The
upstream source explains the relocation strategy but does not establish
the exact cause in that release. Look at the [actual responses](../benchmarks/cross-language-v1/ailang/outline/local.json)
and [repeat](../benchmarks/cross-language-v1/ailang/outline/replay.json). Both states preserve the discrepancy.

| Requested declarations | AILANG exact selections | SEMAPRAX exact selections |
| --- | --- | --- |
| `Item`, `value`, `flag` | `Item` | All three |
| `Choice`, `Ready`, `Done` | `Choice`, `Done` | All three |
| `score` renamed to `estimate`, `main` | Both | Both |

The [development revision](https://github.com/sunholo-data/ailang/tree/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd)
was unchanged since review XI. The open list contained 72 issues and three
PRs. The [release we executed](https://github.com/sunholo-data/ailang/releases/tag/v1.1.0)
predates proposed changes. These upstream items informed what we tested.

- [PR #2852](https://github.com/sunholo-data/ailang/pull/2852/files) addresses
  ADT identity, comment preservation and diagnostics among other changes.
  [#2379](https://github.com/sunholo-data/ailang/issues/2379) illustrates why symbol spelling alone cannot identify a constructor.
  We retain stable identities and parentage, and test misleading comment text.
- [#2618](https://github.com/sunholo-data/ailang/issues/2618) describes errors without useful local context. An agent inspecting
  a declaration can now take its exact name, enclosing range and direct
  owner without scanning the whole semantic graph.
- [PR #2828](https://github.com/sunholo-data/ailang/pull/2828/files)
  studies the model and harness together. [#2617](https://github.com/sunholo-data/ailang/issues/2617) reports a stale prompt
  version. The experiment binds the binary, server modules, fixture and
  tokenizer identities. A source comparison alone cannot establish what a
  released tool returns.
- [PR #2849](https://github.com/sunholo-data/ailang/pull/2849) discusses
  platform-specific observations. The timings here come from one local
  Apple Silicon host. Windows, Linux and other builds need separate runs.

## What changed in SEMAPRAX

[#1461](https://github.com/wavect/semaprax/issues/1461) · [#1462](https://github.com/wavect/semaprax/issues/1462) · [#1463](https://github.com/wavect/semaprax/issues/1463) · [#1464](https://github.com/wavect/semaprax/issues/1464)

[The compiler](../src/cli/editor_buffer/outline.rs) parses and resolves
the entire standalone buffer, checks the explicit ID of each entry and
looks up its exact identifier token. It refuses selected Rust imports
without an authenticated index. The [wire contract](EDITOR-CALL-SITES-V1.md#checked-declaration-outline)
covers generic functions, records, variants with payloads, classes, resources,
interface imports and protocol requirements. Resource lifecycle IDs are
checked but do not appear as separate symbols. Module uses, agents, protocol
implementations and session protocols are outside this projection.

[#1465](https://github.com/wavect/semaprax/issues/1465) · [#1466](https://github.com/wavect/semaprax/issues/1466) · [#1467](https://github.com/wavect/semaprax/issues/1467) · [#1468](https://github.com/wavect/semaprax/issues/1468) · [#1469](https://github.com/wavect/semaprax/issues/1469) · [#1470](https://github.com/wavect/semaprax/issues/1470) · [#1478](https://github.com/wavect/semaprax/issues/1478)

The [editor](../scripts/editor_lsp/README.md) validates the source digest,
schema, ordered ranges, parent and child relationships, identities and name
bytes. Nested clients get ID details and separate declaration and selection
ranges. Other clients get flat name locations with immediate container names.
Selection expands from a field name through its declaration and owner.
Multiline folds respect the client limit. Mixed-module hover and definition
apply at exact declarations. Verified direct references and rename retain the
narrower function profile. There is no workspace index or cross-file rename.

A first implementation launched a separate compiler on every new snapshot.
The [private session](DIAGNOSTIC-WRITER-V1.md#standalone-editor-requests)
now reuses the process for diagnostics and outlines. A string requests a fresh
outline. Arrays preserve the exact verdict response. The session counts both
against the same budgets. A successful outline can be reused on this document
version. Failed projections have no cache entry. A blocked buffer loses its
entry, and a new snapshot starts empty. A [counting test](../scripts/editor_lsp/test_cache.py)
checks actual calls and invalidation. The [live transport test](../scripts/editor_lsp/test_worker.py)
checks rotation, standalone parity and process reuse. The compiler analyzes
each request independently.

## Query latency and coverage

[#1471](https://github.com/wavect/semaprax/issues/1471) · [#1473](https://github.com/wavect/semaprax/issues/1473) · [#1476](https://github.com/wavect/semaprax/issues/1476)

Each column gives primary and replay medians in milliseconds across four
alternating passes per server. The first request follows a clean diagnostic
response. The repeat follows immediately. The next pair follows a rename of
the function and its call. AILANG uses a scratch file and a save notification.
SEMAPRAX receives only unsaved text. [Protocol and controls](../benchmarks/cross-language-v1/ailang/outline/README.md)

| Server | Initial outline | Repeat | Changed outline | Repeat |
| --- | ---: | ---: | ---: | ---: |
| AILANG | 18.86 / 19.89 | 0.183 / 0.184 | 10.78 / 11.23 | 0.176 / 0.170 |
| SEMAPRAX | 2.73 / 2.69 | 0.155 / 0.140 | 1.24 / 1.28 | 0.130 / 0.150 |

These are request-to-response latencies, including protocol overhead and any
work the server still has pending. The initial result excludes launch, open
and the preceding diagnostic response. The repeated cases are too close to
draw general speed conclusions. The [mutation tests](../benchmarks/cross-language-v1/ailang/outline/test_evidence.py)
check missing children, incorrect positions and IDs, stale fixtures, counts,
timings and response hashes. Both runs reproduced all non-timing data.

## Which representation to send

[#1472](https://github.com/wavect/semaprax/issues/1472)

All counts below cover the initial state. The framed responses include the
protocol header. The compiler and compact responses include their terminating
LF and source binding. [Measurements](../benchmarks/cross-language-v1/ailang/outline/local.json)

| Representation | Bytes | cl100k_base | o200k_base |
| --- | ---: | ---: | ---: |
| AILANG source | 158 | 47 | 47 |
| SEMAPRAX source | 317 | 101 | 101 |
| AILANG document symbols | 1,189 | 354 | 357 |
| SEMAPRAX document symbols | 1,876 | 535 | 533 |
| SEMAPRAX compiler outline | 1,180 | 354 | 358 |
| SEMAPRAX compact outline | 533 | 197 | 200 |
| SEMAPRAX `Item` subtree | 264 | 110 | 110 |
| SEMAPRAX `flag` field with owner | 175 | 76 | 76 |

Across initialization, two states, four queries and shutdown, both directions
totaled 8,585 bytes and 2,530 / 2,541 tokens for AILANG, versus 11,390 bytes
and 3,262 / 3,253 tokens for SEMAPRAX. Request sizes depend on the URI.
The compact response reduces SEMAPRAX's own compiler outline by about 44%
on both tokenizers. It is an alternative local agent format. These savings
do not apply automatically to a normal LSP client.

- Send source for reading this small program. It is shorter than either full
  outline and includes the bodies.
- Use [compact.py](../scripts/editor_lsp/compact.py) for exact identities and
  offsets. Supply `--id` for a known declaration. Missing IDs and insufficient
  budgets refuse the request without truncation.
- Use hierarchical LSP for display, folds and selections. Keep the complete
  diagnostic evidence for a repair.

## Startup and repeated checks

[#1474](https://github.com/wavect/semaprax/issues/1474) · [#1475](https://github.com/wavect/semaprax/issues/1475)

Removing the command-line parser dependency from the server launch path
reduced paired first-result medians from 43.30 to 40.78 ms and from 43.34
to 40.50 ms. Each run alternated six previous and current pairs with the
same current compiler, Python, prewarm option and 32 sources. All 32
notification frames matched the prior implementation. Initialization
capabilities changed. [Launch data](../benchmarks/cross-language-v1/ailang/outline/startup.json) and
[repeat](../benchmarks/cross-language-v1/ailang/outline/startup-replay.json) retain the separate four-way
comparison below, in milliseconds.

| Mode | First diagnostic | Median of 31 update medians | Whole session |
| --- | ---: | ---: | ---: |
| AILANG, text on save | 44.38 / 61.44 | 25.47 / 25.18 | 883.50 / 884.66 |
| AILANG, stored text on save | 39.41 / 38.64 | 24.20 / 24.19 | 840.01 / 841.27 |
| SEMAPRAX, full changes | 46.63 / 50.71 | 1.34 / 1.40 | 160.58 / 169.93 |
| SEMAPRAX, incremental changes | 42.09 / 43.19 | 1.43 / 1.43 | 159.97 / 162.04 |

The first response predates any save. Variation between AILANG lanes at
startup cannot be attributed to their later save payloads. AILANG had the
quickest first result in both runs. SEMAPRAX finished these update histories
sooner. File writes before sending AILANG changes count toward whole-session
wall time. Neither history measures an IDE, model completion quality, project
analysis or machine-code execution.

The focused run covered 33 editor-buffer tests, four session tests, one
frozen help regression, 48 editor tests and eight benchmark controls. The
full gate and routes that could expand into it were excluded.
