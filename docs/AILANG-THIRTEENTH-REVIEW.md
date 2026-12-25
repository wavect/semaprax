# AILANG review XIII | Can an editor trust a lookup after a rename?

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: language designers and benchmark maintainers.

20 December 2026 · [Review XII](AILANG-TWELFTH-REVIEW.md) · [Draft PR #1022](https://github.com/wavect/semaprax/pull/1022) · [#1495](https://github.com/wavect/semaprax/issues/1495)

**SEMAPRAX returned the same correct locations on edited and freshly opened
text.** In AILANG v1.1.0, a lookup from a call worked initially. After the
function changed from `score` to `estimate`, the same request returned
the old call ranges. A fresh process on identical final bytes recovered
the correct locations. The distinction matters for an agent using the
answer to plan its next edit.

[Reproduce the trials](../benchmarks/cross-language-v1/ailang/navigation/README.md) or
[configure the standalone editor](../scripts/editor_lsp/README.md).

## The source review

The [development revision](https://github.com/sunholo-data/ailang/tree/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd)
and 75 open items, including three PRs, were unchanged from review XII.
The [version executed](https://github.com/sunholo-data/ailang/releases/tag/v1.1.0)
was the pinned darwin/arm64 release. Development source and proposals
inform the analysis. Only observations from the release enter the tables.

- The [server](https://github.com/sunholo-data/ailang/blob/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd/internal/lsp/server.go#L101-L130) advertises
  definition and references. The [position index](https://github.com/sunholo-data/ailang/blob/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd/internal/lsp/index.go)
  maps source positions to identifiers. [Definition](https://github.com/sunholo-data/ailang/blob/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd/internal/lsp/definition.go#L44-L95)
  also looks outside the current file. This is a genuine advantage for
  project work that the standalone SEMAPRAX adapter cannot match.
- [References](https://github.com/sunholo-data/ailang/blob/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd/internal/lsp/references.go#L35-L110) looks up
  an identifier in a path-keyed index and searches other open documents
  for matching names. Declaration inclusion is a separate step. This
  made it important to query from both the function name and a use.
  SEMAPRAX groups verified calls by stable identity within a single module.
  Two independent buffers with the same spelling cannot create an edge.
- The [document handlers](https://github.com/sunholo-data/ailang/blob/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd/internal/lsp/document_sync.go#L10-L65)
  update stored text on change and run diagnostics on save. The lookup
  paths reuse cached indexes. A clean diagnostic alone did not establish
  that subsequent navigation reflected the changed bytes. The fresh-process
  control isolates session history. It cannot identify the precise cause
  of the observed behavior inside the release binary.
- [PR #2852](https://github.com/sunholo-data/ailang/pull/2852/files) and
  [#2379](https://github.com/sunholo-data/ailang/issues/2379) highlight ambiguity in identities. [#2521](https://github.com/sunholo-data/ailang/issues/2521) reports a separate
  alias and effects issue. Our direct-call view refuses indirect invocation,
  closures and function references. It makes no claim to resolve arbitrary
  effects through aliases.
- [PR #2828](https://github.com/sunholo-data/ailang/pull/2828/files)
  studies the model and harness jointly. This review charges complete
  requests and replies, including edit bookkeeping. [PR #2849](https://github.com/sunholo-data/ailang/pull/2849)
  discusses platform-specific CI observations. All timings below are
  local to one Mac and the recorded tool versions.

## The rename experiment

[#1490](https://github.com/wavect/semaprax/issues/1490) · [#1494](https://github.com/wavect/semaprax/issues/1494) · [#1496](https://github.com/wavect/semaprax/issues/1496) · [#1497](https://github.com/wavect/semaprax/issues/1497)

Each source defines a function and calls it twice from `main`. We opened
the initial source, queried it, changed the declaration and both calls,
waited for a clean diagnostic and repeated the same queries. AILANG also
received a save with changed text and matching scratch-file bytes. SEMAPRAX
used unsaved text throughout. Each row below reports exact locations
divided by expected locations for one request. Repetitions agreed.
[First run](../benchmarks/cross-language-v1/ailang/navigation/local.json) · [Independent replay](../benchmarks/cross-language-v1/ailang/navigation/replay.json)

| Request | AILANG initial | AILANG edited | AILANG fresh final | SEMAPRAX all three |
| --- | ---: | ---: | ---: | ---: |
| Definition from first use | 1/1 | 0/1 | 1/1 | 1/1 |
| References from declaration, including declaration | 0/3 | 0/3 | 0/3 | 3/3 |
| References from first use, including declaration | 3/3 | 0/3 | 3/3 | 3/3 |
| Uses only from first use | 2/2 | 0/2 | 2/2 | 2/2 |

The two edited AILANG reference requests from a use each returned two
unexpected ranges. Both matched the original `score` sites at zero-based
columns [33,38) and [44,49) on line 2. The declaration-origin query
returned no locations even in fresh processes. The final control opened
the identical renamed source directly in two independent servers per
language per run. It distinguishes a missed declaration lookup from a
stale call range.

Each run alternated four passes per server. Definition was the first
navigation request on each snapshot. Medians in milliseconds include
protocol work through parsing the reply. The order favors reuse for later
requests. The changed AILANG definition returned no location, so that
timing is a failed lookup.

| Definition lookup | Initial | Immediate repeat | After rename | Immediate repeat |
| --- | ---: | ---: | ---: | ---: |
| AILANG | 13.39 / 24.49 | 15.85 / 12.57 | 16.10 / 21.01 | 12.43 / 12.20 |
| SEMAPRAX | 6.97 / 6.39 | 0.118 / 0.118 | 2.92 / 2.61 | 0.088 / 0.092 |

A complete two-state session with 16 queries cost 13,096 bytes and
3,887 / 3,938 tokens for AILANG versus 16,731 bytes and 4,966 / 5,023
tokens for SEMAPRAX. All paired token counts use `cl100k_base` then
`o200k_base`. These totals include requests, diagnostics, responses and
lifecycle messages. URI length affects costs. The number of returned
locations also differs. An empty response can be inexpensive and unusable.

## Implementation and trust boundaries

[#1479](https://github.com/wavect/semaprax/issues/1479) · [#1480](https://github.com/wavect/semaprax/issues/1480) · [#1481](https://github.com/wavect/semaprax/issues/1481) · [#1482](https://github.com/wavect/semaprax/issues/1482) · [#1483](https://github.com/wavect/semaprax/issues/1483) · [#1484](https://github.com/wavect/semaprax/issues/1484)

1. The [compiler session](DIAGNOSTIC-WRITER-V1.md#standalone-editor-requests)
   accepts a single-key `symbols` object in its explicit editor mode.
   An admitted response matches the one-shot projection byte for byte.
   Existing session modes still refuse object requests.
2. [The client](../scripts/editor_lsp/navigation.py) validates operation,
   source digest, complete ordered declarations, target spelling, name
   boundaries and caller extents before retaining a positive inventory.
   The compiler remains authoritative for semantic resolution.
3. [The session](../scripts/editor_lsp/session.py) assigns each accepted
   document snapshot a unique number. Blocking or replacing a document
   drops the call inventory. A close and reopen cannot revive an item,
   even when URI, version and bytes repeat. [Cache tests](../scripts/editor_lsp/test_site_cache.py)
   move call sites and change both equal-length and unequal-length names.
   Rename still checks live compiler evidence.
4. [Call hierarchy and highlights](../scripts/editor_lsp/relations.py)
   group repeated direct calls and preserve their individual ranges.
   Follow-up requests must echo the exact snapshot-bound item. Open-buffer
   symbol search includes member owners and can find an ID across
   documents. It reads no client paths. Results are limited to 256.
5. The [live tests](../scripts/editor_lsp/test_relations_live.py) exercise
   both position encodings, two open documents, invalid updates, recovery
   and stale continuation items. The server provides no new write authority.

## What to send to an agent

[#1488](https://github.com/wavect/semaprax/issues/1488) · [#1491](https://github.com/wavect/semaprax/issues/1491)

[Call context measurements](../benchmarks/cross-language-v1/ailang/navigation/costs.json) select
`probe.score` in two otherwise equivalent workloads. The larger one
adds 32 unrelated declarations. Full inventory and selected context both
include a source digest and LF. The selected context retains two functions
and both call edges, including source offsets.

| Workload | Source | Full compiler symbols | Selected call neighborhood |
| --- | ---: | ---: | ---: |
| Two functions | 45 / 45 | 140 / 142 | 94 / 92 |
| 34 functions | 621 / 621 | 770 / 772 | 96 / 94 |

Send the smaller source when reading code. For a known identity in the
larger module, [the compact client](../scripts/editor_lsp/neighborhood.py)
saves about 88% relative to the complete compiler inventory. It computes
the selection locally after receiving the full report. Savings apply to
what the agent receives. The representation omits unrelated functions and
the function bodies. It cannot authorize a rename.

## Highlighting while editing

[#1485](https://github.com/wavect/semaprax/issues/1485) · [#1486](https://github.com/wavect/semaprax/issues/1486) · [#1487](https://github.com/wavect/semaprax/issues/1487) · [#1492](https://github.com/wavect/semaprax/issues/1492)

[Semantic tokens](../scripts/editor_lsp/highlighting.py) distinguish
declaration names from direct calls and omit unrelated text. Range queries
use document-relative coordinates. A full result ID binds the snapshot,
version, source and position encoding. An unknown baseline triggers a full
result. A previous vector is eligible only across a single accepted change.

The [live trial](../benchmarks/cross-language-v1/ailang/navigation/tokens.json) starts with 34 functions
and two calls, then adds a third call. An unchanged request returned zero
edits. The changed delta inserted one five-integer token at array offset
180. Replaying it recovered the complete 37-token vector. The table counts
model tokens across both directions, including framing and result IDs.

| Exchange | Bytes | cl100k_base | o200k_base |
| --- | ---: | ---: | ---: |
| Initial full | 810 | 503 | 504 |
| Unchanged delta | 512 | 189 | 191 |
| Changed delta | 561 | 215 | 218 |
| Full after change | 821 | 518 | 518 |

The changed exchange used about 58% fewer tokens than the equivalent full
exchange. Both SEMAPRAX-only cost studies reproduced byte for byte. The
tests establish the encoded positions and reconstruction. They do not
measure editor rendering time or model accuracy.

## Startup and repeated diagnostics

[#1489](https://github.com/wavect/semaprax/issues/1489) · [#1493](https://github.com/wavect/semaprax/issues/1493)

The [launcher](../scripts/editor_lsp/launch.py) starts the optional private
checker while the server loads its transport. Path objects are deferred
until a one-shot operation needs them. Setup and idle exits reap the child.
In six alternating pairs per run against [review XII](../benchmarks/cross-language-v1/ailang/navigation/previous.json),
median time to first diagnostics moved from 48.02 to 45.80 ms and from
48.14 to 46.10 ms. Both implementations used the current compiler. Every
diagnostic frame matched across the 32-state history.

The [four-mode comparison](../benchmarks/cross-language-v1/ailang/navigation/startup.json) and
[repeat](../benchmarks/cross-language-v1/ailang/navigation/startup-replay.json) are separate measurements.
Times are milliseconds. Updates use the median of 31 per-state medians.

| Input mode | First diagnostic | Updates | Whole session |
| --- | ---: | ---: | ---: |
| AILANG, text on save | 44.00 / 53.69 | 24.01 / 25.69 | 805.28 / 853.52 |
| AILANG, stored text on save | 49.12 / 42.78 | 23.14 / 23.84 | 792.62 / 769.76 |
| SEMAPRAX, full changes | 45.86 / 46.54 | 1.68 / 1.63 | 182.72 / 185.24 |
| SEMAPRAX, incremental changes | 45.31 / 45.81 | 1.72 / 1.72 | 184.49 / 186.33 |

AILANG had the quickest first diagnostic in each run, with a different
mode winning each time. That first result precedes any save. SEMAPRAX
completed the subsequent histories sooner. Whole-session wall time includes
the AILANG scratch writes preceding changes. Results do not establish
cross-host performance or a general language ranking.

Verification included five compiler-session tests, 33 editor-buffer tests,
67 editor tests and 12 benchmark controls. The full gate and routes that
could widen into it were excluded.
