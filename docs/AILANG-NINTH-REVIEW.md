# AILANG review IX | The file is already here

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: language designers and benchmark maintainers.

20 December 2026 · [Review VIII](AILANG-EIGHTH-REVIEW.md) · [Draft PR #1022](https://github.com/wavect/semaprax/pull/1022) · [#1419](https://github.com/wavect/semaprax/issues/1419)

On the exact larger edit history from review VIII, SEMAPRAX used 117
tokens and AILANG 257 when both local clients already held the source.
Charging the initial raw file once reverses the result to 712 and 623.
A client should decide whether the initial file must travel before
choosing how to send a change.

## Evidence

We rechecked [development head 11f45ad](https://github.com/sunholo-data/ailang/tree/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd)
and the list of 74 open issues and pull requests. The head and list matched
review VIII. [PR #2828](https://github.com/sunholo-data/ailang/pull/2828/files)
covers model registry and evaluation changes including staleness checks.
[PR #2849](https://github.com/sunholo-data/ailang/pull/2849) documents
platform timing concerns. We pinned the same
[v1.1.0 release](https://github.com/sunholo-data/ailang/releases/tag/v1.1.0)
and replayed actual earlier inputs and outputs. The source links below
describe the development tree. All runtime observations are local.

## 1. Check one complete rename

AILANG's [document synchronization](https://github.com/sunholo-data/ailang/blob/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd/internal/lsp/document_sync.go#L23-L49)
keeps the most recent complete buffer on change and publishes diagnostics
on save. Renaming a declaration separately from its callers can create
intermediate errors. A SEMAPRAX client can now check the declaration and
all references together without writing anything to disk.

- `check --edits-json --multi` accepts 1–128 strictly ordered, disjoint
  ranges against a single SHA-256 digest. Offsets refer to the unmodified
  prior UTF-8 bytes. The entire frame must validate before candidate assembly.
- `--full` returns the exact one-item batch reply, with the canonical
  revision on success. A rejected source remains the next repair base.
  The command keeps previously completed replies visible on a later
  malformed frame.
- The [local client](../scripts/check_edits/README.md) accepts an explicit
  base file and checks the initial digest. It derives subsequent digests,
  runs one compiler process and rereads the file before releasing any
  replies. The request cannot select a path. Edit-and-restore races remain
  possible. A successful response leaves the original source untouched.

The [wire contract](DIAGNOSTIC-WRITER-V1.md#several-replacements-in-one-frame)
keeps the original single-range mode. All modes reanalyze reconstructed
source. See [#1412](https://github.com/wavect/semaprax/issues/1412), [#1413](https://github.com/wavect/semaprax/issues/1413), [#1414](https://github.com/wavect/semaprax/issues/1414) and [#1415](https://github.com/wavect/semaprax/issues/1415).

### Token costs by boundary

The [rename trial](../benchmarks/cross-language-v1/ailang/rename/README.md) changes `score` to `estimate`
in one declaration and two calls, passes a boolean to an integer parameter
and restores the integer. Both tools must return success, success, error,
success. The [receipt](../benchmarks/cross-language-v1/ailang/rename/local.json) records every state,
including the initial check. These `o200k_base` totals count four actual
AILANG JSON replies or four SEMAPRAX brief replies. Both comparison drivers
also record `cl100k_base`.

| Four checks | Full sources | One covering edit per round with local base | Disjoint edits with local base | Disjoint edits plus one raw base transfer |
| --- | ---: | ---: | ---: | ---: |
| Small AILANG | 322 | 279 | 268 | 301 |
| Small SEMAPRAX | 219 | 139 | 121 | 166 |
| 32 extra declarations, AILANG | 1,730 | 672 | 280 | 665 |
| 32 extra declarations, SEMAPRAX | 2,525 | 757 | 134 | 755 |

The gap between a single covering edit and disjoint edits comes from the
unchanged declarations between the definition and its uses. On the larger
SEMAPRAX case the disjoint plan cost 92 request tokens and the four brief
replies cost 42. AILANG's plan cost 89 and its replies cost 191. Both
plans count the initial digest, all ranges, replacement strings, JSON
and LF. AILANG receives reconstructed files through its actual release CLI.
The client transport is a controlled comparison, separate from compiler IPC
and any model billing. If full SEMAPRAX evidence is needed, the four replies
cost 498, raising that local-base exchange to 590 tokens.

### The older workload as a control

The [earlier receipt](../benchmarks/cross-language-v1/ailang/edits/local.json) included no rename.
The new driver requires the same source, framed edits, response hashes
and token counts at each step. This isolates what changed when the client
already has a file and can derive the next three source hashes itself.

| Larger review VIII history | AILANG | SEMAPRAX |
| --- | ---: | ---: |
| Original selected transport | 734 | 830 |
| Base already held locally | 257 | 117 |
| Base sent once plus new request and replies | 623 | 712 |

The last row counts 366 and 595 raw base tokens respectively. The
SEMAPRAX source still costs more, including explicit declaration identities.
For the tiny history the local-base totals were 251 and 105. See [#1416](https://github.com/wavect/semaprax/issues/1416),
[#1418](https://github.com/wavect/semaprax/issues/1418) and [#1420](https://github.com/wavect/semaprax/issues/1420).

### Four checks with revision evidence

The numbers below are median **sequence totals** in milliseconds across
four rotated passes. Independent runs launch four processes. The last
column includes local preparation, one compiler launch, four complete
revision-mode checks, response validation and the base reread.

| Rename workload | AILANG file checks | SEMAPRAX brief | SEMAPRAX full, separate | SEMAPRAX full, one process |
| --- | ---: | ---: | ---: | ---: |
| Small | 96.13 | 37.24 | 685.83 | 270.27 |
| 32 extra declarations | 100.25 | 50.80 | 715.26 | 272.27 |

One process reduced full-check time by about 61–62%. Every response had
to equal the corresponding independent check. Brief SEMAPRAX replies omit
revision evidence. Full revision sequences remain slower than AILANG file
checks. The release and development builds, input transports and evidence
differ. The [procedure](../benchmarks/cross-language-v1/ailang/rename/README.md#timing) lists exclusions.
See [#1417](https://github.com/wavect/semaprax/issues/1417).

## 2. Count the errors a model reads

[#539](https://github.com/sunholo-data/ailang/issues/539) describes foreign syntax leading to distracting follow-on errors.
[#934](https://github.com/sunholo-data/ailang/issues/934) reports larger cascades. AILANG's [error renderer](https://github.com/sunholo-data/ailang/blob/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd/internal/parser/parser_error.go#L99-L116)
can include a fix inside the message. Counting structured error objects
alone misses those suggestions and multiple embedded diagnostics.

The [paired controls](../benchmarks/cross-language-v1/ailang/dialect/README.md) test `function` as a declaration
starter and `elif` inside an expression. Both tools rejected each mistake
and accepted the corresponding repair. The [raw observations](../benchmarks/cross-language-v1/ailang/dialect/local.json)
retain the messages and count diagnostic headings inside them separately.

| Mistake | AILANG JSON errors | Embedded AILANG diagnostics | AILANG reply tokens | SEMAPRAX reply tokens |
| --- | ---: | ---: | ---: | ---: |
| `function` | 1 | 2 | 201 | 61 |
| `elif` | 1 | 5 | 355 | 59 |

AILANG suggested the `func` and `else` tokens in its error text. SEMAPRAX
keeps one `SPX-P104` and the original span, with a structured example of
`fn` or `else if`. Its two successful JSON controls cost 56 and 51 tokens
versus 30 each for AILANG. The new hints also recognize `func`, `def` and
`elseif` in the supported positions without reserving those names.
Statement-position `switch` and general dialect conversion are outside
this change. We measured response sizes, not how often a model repairs
the program. See [#1409](https://github.com/wavect/semaprax/issues/1409), [#1410](https://github.com/wavect/semaprax/issues/1410) and [#1411](https://github.com/wavect/semaprax/issues/1411).

## 3. Follow a read through a helper

AILANG's [local function summaries](https://github.com/sunholo-data/ailang/blob/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd/internal/types/ifc_summary_local.go#L11-L31)
model parameter labels, callable arguments and inferred sink constraints.
[#2591](https://github.com/sunholo-data/ailang/issues/2591) raises the question of choosing sinks. The [SEMAPRAX review](../scripts/graph_review/FS-FLOW.md)
now follows direct pure scalar calls from a selected filesystem function.
It checks each argument in caller order and evaluates dependencies in a
fresh parameter environment. An unused argument contributes no dependency
to the return value. Effects in the caller's argument still count.

In a [live two-helper test](../scripts/graph_review/test_fs_flow.py) the
outer helper forwards a read-derived length. The inner helper initially
returns a constant. Changing that body to compare its parameter with zero
changes the policy from `no_witness` to `deny` because the result controls a
write. The paired report adds a control-site witness. Repeated receipts
match and using the first selection on the second source refuses.

A global work bound applies across expansions. Recursion, ambiguous
targets, helper effects, contract-bearing helpers, mismatched call
inventories and unsupported bodies refuse. This is a bounded external
graph analysis of one selected root. AILANG supports broader compiler
label propagation including first-class function values. The trial
establishes no general noninterference theorem. See [#1406](https://github.com/wavect/semaprax/issues/1406), [#1407](https://github.com/wavect/semaprax/issues/1407)
and [#1408](https://github.com/wavect/semaprax/issues/1408).

## Checks and limits

73 focused tests passed under sequential memory monitoring, comprising 29
parser cases, 13 checker projections, 17 flow checks, six resident-client
tests, three dialect controls and five rename controls. Eight additional
live client invocations exercised success, rejection, stale inputs and
malformed edits in both reply modes. Both comparison drivers reproduced
outside timing. The full gate, release build, cross-host behavior and
general backend correctness were outside this run.
