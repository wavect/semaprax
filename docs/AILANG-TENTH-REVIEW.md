# AILANG review X | What to send on the first edit

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: language designers and benchmark maintainers.

20 December 2026 · [Review IX](AILANG-NINTH-REVIEW.md) · [Draft PR #1022](https://github.com/wavect/semaprax/pull/1022) · [#1435](https://github.com/wavect/semaprax/issues/1435)

Three choices matter independently. Decide whether the receiver already has
the file, whether the consumer needs a revision, and whether a policy applies
to permissions or to a particular data flow.

| Caller need | Route | Evidence to keep |
| --- | --- | --- |
| Local exact file | [Resident plan](../scripts/check_edits/README.md) | Source digest and ordered edit rounds |
| Initial file must travel | [Source client](../scripts/source_lines/README.md) | Cheapest complete raw, template or dictionary request under the chosen vocabulary |
| Diagnostics while typing | `check --edits-json --multi` | Ordered brief replies, associated by the caller |
| Verified revision at every step | Add `--full` | Complete batch reply per source, with revision on success |
| No declared filesystem write authority | [Read-only check](FILESYSTEM-IO-V1.md#standalone-read-only-policy-check) | Verified declaration inventory and source digest |
| Selected reads reaching a write | [Flow review](../scripts/graph_review/FS-FLOW.md) | Complete live site inventory and call-specific witnesses |

## What changed upstream

The [development tree](https://github.com/sunholo-data/ailang/tree/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd)
and 74 open items matched review IX. The two open PRs point to different
comparison risks. [PR #2828](https://github.com/sunholo-data/ailang/pull/2828/files)
tracks model and harness freshness. [PR #2849](https://github.com/sunholo-data/ailang/pull/2849)
records platform timing concerns. We therefore replayed prior workloads
against the same [AILANG v1.1.0 release](https://github.com/sunholo-data/ailang/releases/tag/v1.1.0)
and kept two local timing runs. Source links describe development head.
The executable reports commit `154bc3aa5df701f331cfe7da7e44038e5060b26a`.

## Initial source, rename, type error and repair

[#1427](https://github.com/wavect/semaprax/issues/1427) · [#1428](https://github.com/wavect/semaprax/issues/1428) · [#1430](https://github.com/wavect/semaprax/issues/1430) · [#1431](https://github.com/wavect/semaprax/issues/1431) · [#1432](https://github.com/wavect/semaprax/issues/1432) · [#1434](https://github.com/wavect/semaprax/issues/1434) · [#1436](https://github.com/wavect/semaprax/issues/1436)

The [transfer driver](../benchmarks/cross-language-v1/ailang/transfer/README.md) reconstructs exactly the
four snapshots, offsets and compiler frames from [review IX](../benchmarks/cross-language-v1/ailang/rename/local.json).
All ordered brief responses, AILANG JSON and full SEMAPRAX responses must
match, including the rejected intermediate source. The transport preserves
persistent IDs, comments, line endings and whitespace. A candidate that costs
more than raw input loses, even when it reduces bytes.

Each cell counts a complete history in `o200k_base` / `cl100k_base` tokens.
The prior column charges the raw base and the plan separately. The new
request includes a mode byte, the complete digest-bound plan and LF, plus
the exact payload with any packet metadata. Replies are charged individually.

| Extra declarations | Language | Prior total | Chosen request | Replies | New total |
| ---: | --- | ---: | ---: | ---: | ---: |
| 0 | SEMAPRAX | 166 / 164 | 127 / 126 raw | 40 / 39 | 167 / 165 |
| 0 | AILANG | 301 / 301 | 111 / 111 raw | 191 / 191 | 302 / 302 |
| 32 | SEMAPRAX | 755 / 753 | 228 / 225 template | 42 / 41 | 270 / 266 |
| 32 | AILANG | 665 / 663 | 205 / 200 template | 191 / 191 | 396 / 391 |

The larger SEMAPRAX request still costs 23 more o200k tokens. Its responses
save 149. The resulting 126-token advantage depends on the reply projection.
AILANG receives reconstructed files through its real `check --json` command.
Both use the same external adapter. Neither compiler consumes compressed
source natively. These are counts at a caller boundary with a provisioned
decoder. Billing, chat framing, model accuracy and the cost of explaining
the format are outside the trial. A raw small request pays one extra token.
Keep a locally available base local.

### How often does a real file compress?

The arithmetic template won **zero of 34** comparisons on the
[pinned top-level examples](../benchmarks/cross-language-v1/ailang/transfer/examples.json). A second codec
replaces repeated phrases with single bytes from a per-file dictionary. The
decoder checks the header, unique keys, nonrecursive expansions, output length
and content digest. The sender charges every key and definition.

| Standalone example corpus | Raw | Selected | Files using a dictionary |
| --- | ---: | ---: | ---: |
| o200k_base | 18,871 | 16,858 | 3 |
| cl100k_base | 18,865 | 16,833 | 3 |

The [per-file results](../benchmarks/cross-language-v1/ailang/transfer/local.json) include both losing and
winning alternatives. [HTTP routing](../examples/http_app_routing.spx)
accounts for 1,999 of the 2,013 o200k tokens saved. Lazy iterator adapters
save 12 and HTTP GET saves two. The median file saves zero. This separate
test compares each original file with complete packets, without edits or
replies. For the router, a live dictionary request appending a comment also
reproduced the resident client's brief and full checks.

## How long until a full stream pays off?

[#1433](https://github.com/wavect/semaprax/issues/1433)

AILANG's [LSP document sync](https://github.com/sunholo-data/ailang/blob/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd/internal/lsp/document_sync.go#L23-L49)
stores a changed buffer and triggers diagnostics on save. This suggested
measuring time to the next usable reply. The [experiment](../benchmarks/cross-language-v1/ailang/feedback/README.md)
uses 32 distinct source states with alternating accepted and rejected states.
It waits for each complete reply before sending another edit. Four rotated
passes produced the following median cumulative milliseconds. Every SEMAPRAX
response had to equal an independent check byte for byte.

| Responses | Fresh AILANG process per file | SEMAPRAX brief stream | SEMAPRAX full stream |
| ---: | ---: | ---: | ---: |
| 1 | 27.4 | 14.0 | 238.4 |
| 4 | 103.0 | 21.4 | 249.8 |
| 8 | 204.4 | 34.1 | 270.3 |
| 11 | 282.1 | 46.0 | 289.8 |
| 12 | 306.1 | 46.9 | 290.7 |
| 16 | 408.2 | 59.4 | 311.0 |
| 32 | 816.3 | 109.3 | 392.4 |

In both the [first run](../benchmarks/cross-language-v1/ailang/feedback/local.json) and
[repeat](../benchmarks/cross-language-v1/ailang/feedback/replay.json), the full stream first had a lower
cumulative median at response 12. Brief had a lower median from response
one. Across runs the tools, source, frames and replies matched. The first
stream result includes launch. AILANG time excludes creating each input
file and includes process exit. The development SEMAPRAX and release AILANG
builds differ, as do transport and evidence. This comparison does not
exercise a warm AILANG server. Twelve is a local observation, unsuitable as
a hard-coded routing threshold. A consumer that requires revisions must
request them even for a short history.

## Filesystem authority and helper calls

[#1421](https://github.com/wavect/semaprax/issues/1421) · [#1422](https://github.com/wavect/semaprax/issues/1422) · [#1423](https://github.com/wavect/semaprax/issues/1423) · [#1429](https://github.com/wavect/semaprax/issues/1429)

[#2590](https://github.com/sunholo-data/ailang/issues/2590) asks for read-only access. The [standard library](https://github.com/sunholo-data/ailang/blob/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd/std/fs.ail#L21-L53)
assigns `FS` to reads, writes and appends. [#2519](https://github.com/sunholo-data/ailang/issues/2519) reports differences
between declared and runtime enforcement for other effects. It motivates
checking the two layers independently. These [six paired checks](../benchmarks/cross-language-v1/ailang/fs_policy/local.json)
exercise declarations only. We ran neither program's filesystem operations.

| Pair | AILANG ordinary | SEMAPRAX ordinary | SEMAPRAX read-only |
| --- | --- | --- | --- |
| Pure | Accept | Accept | Allow |
| Read | Accept | Accept | Allow |
| Declared write | Accept | Accept | Deny |
| Unused permission | Accept | Accept | Deny |
| Disconnected writer | Accept | Accept | Deny |
| Write without declared effect | Missing FS | SPX-E102 | Invalid with identical diagnostics |

AILANG's write control calls the library directly. The SEMAPRAX control
calls a writer and reports both declaration IDs. Its standalone policy denies
the whole module even when no path from `main` reaches the writer. A valid
declaration alone cannot authorize a runtime provider. The caller still
chooses a host, capabilities and path policy.

[#1424](https://github.com/wavect/semaprax/issues/1424) · [#1425](https://github.com/wavect/semaprax/issues/1425) · [#1426](https://github.com/wavect/semaprax/issues/1426)

[#2591](https://github.com/sunholo-data/ailang/issues/2591) asks for opt-in sink policies. AILANG's [callable summaries](https://github.com/sunholo-data/ailang/blob/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd/internal/types/ifc_summary_local.go#L11-L31)
substitute labels and replay deferred applications, including higher-order
calls. SEMAPRAX now follows scalar arguments and branch control into direct
local write helpers. The selector inventories transitive write IDs from
compiler facts. Analysis independently walks each invocation, matches direct
calls, effect declarations and site ownership, and checks completeness in
`--deny-flow` mode. Two calls can share a sink ID and have different witnesses.
The [live and hostile tests](../scripts/graph_review/test_fs_flow.py) distinguish
constant and read-dependent path lengths and reject omitted sites.

This profile refuses helper reads, recursion and unsupported expression
shapes. It does not model higher-order summaries, timing channels or
arbitrary host behavior. A missing witness establishes no confidentiality
guarantee. Use the module-wide policy when any declared write is unacceptable.

## Reproduction

Follow the [offline setup](../benchmarks/cross-language-v1/ailang/README.md#local-setup), then the
[policy](../benchmarks/cross-language-v1/ailang/fs_policy/README.md), [transfer](../benchmarks/cross-language-v1/ailang/transfer/README.md)
and [feedback](../benchmarks/cross-language-v1/ailang/feedback/README.md) procedures one at a time.
The focused checks included 71 passing tests across CLI projections, flow
review, clients, codecs and benchmark controls, plus real command-line
replays. The transfer and filesystem receipts each repeated byte for byte.
The timing receipts preserve both runs. No full gate or equivalent ran.
