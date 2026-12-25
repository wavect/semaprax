# AILANG review VIII | Checking a sequence of edits

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: language designers and benchmark maintainers.

20 December 2026 · [Review VII](AILANG-SEVENTH-REVIEW.md) · [Draft PR #1022](https://github.com/wavect/semaprax/pull/1022) · [#1401](https://github.com/wavect/semaprax/issues/1401)

All twelve paired programs now check and execute in both languages.
SEMAPRAX's three previous depth refusals are gone on this ladder. For
repeated checks the best request format depends on how much text stays
the same. An exact-source digest can cost more than the entire program.

## What changed upstream

We compared [the three new commits](https://github.com/sunholo-data/ailang/compare/9fad89efdb6eb53162d8a55c8551a0a13762613b...11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd)
and screened 74 open issues and pull requests again. All three commits
concern fine-tuning infrastructure. They shorten the checkpoint interval,
restore adapters in place and check training cache location. Compiler and
library files were unchanged. [PR #2828](https://github.com/sunholo-data/ailang/pull/2828/files)
includes staleness and model entry checks. [PR #2849](https://github.com/sunholo-data/ailang/pull/2849)
tracks triage and Windows timing concerns. We pin source, tools, observations
and driver inputs separately. A performance result on one build cannot
certify a different release or host.

All AILANG runs below use the same [v1.1.0 release](https://github.com/sunholo-data/ailang/releases/tag/v1.1.0)
as review VII. Source links describe the upstream development snapshot.
The local comparisons use SEMAPRAX development builds on one Mac. Every
driver ran twice and reproduced its deterministic fields. Raw timings,
process startup and the cost of preparing requests deserve separate treatment.

## 1. Long boolean expressions

AILANG's [infix parser](https://github.com/sunholo-data/ailang/blob/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd/internal/parser/parser_expr.go#L556-L568)
extends the left expression and parses the right at the operator's precedence.
[Issue #2361](https://github.com/sunholo-data/ailang/issues/2361) describes
expensive deeply nested expressions even when individual types are small.
Its list and concatenation examples differ from our lazy boolean ladder.
We did not reproduce its high-memory cases.

A flat left fold consumes one level per operand. SEMAPRAX now collects only
contiguous runs of one lazy operator in the same precedence frame. It keeps
the old tree through 127 operands inside function bodies and 128 where a
contract can be a root. Beyond that point it recursively halves the run up
to 1,024 terms. Each leaf stays in order. Parenthesized and tighter operands
stay together. The first false `&&` operand or true `||` operand still skips
everything to its right. The first reached failure still wins.

[Parser regressions](../tests/language/control_flow.rs) cover canonical
and graph round trips, contract association, mixed precedence, both
operators at 128, 129, 160 and 1,024 terms and refusal at 1,025. A decisive
operand immediately before a division by zero skips it. Changing that
operand makes the division fail on the interpreter, native C11 and Wasm.
The [128-level tree ceiling](RFC-0001.md) still applies after grouping.
Explicit nesting, deeply embedded shorter runs and arithmetic operators
can still encounter it. See [#1393](https://github.com/wavect/semaprax/issues/1393) and [#1394](https://github.com/wavect/semaprax/issues/1394).

### The same ladder, with all refusals accounted for

[The current driver](../benchmarks/cross-language-v1/ailang/sessions/README.md) retains the old nine
verified replies and checks the three newly successful responses against
independent standalone checks. [Current observations](../benchmarks/cross-language-v1/ailang/sessions/current.json)
cover widths and depths of 4, 64, 127, 128, 129 and 160. Four rotated
passes give 48 shared cold successes and 44 later session observations per
session mode. Three additional diagnostic controls stay outside those medians.

| Reply | Cold median | Later session median |
| --- | ---: | ---: |
| AILANG file check | 25.759 ms | unmeasured |
| SEMAPRAX full | 239.331 ms | 10.423 ms |
| SEMAPRAX verdict | 15.044 ms | 5.755 ms |
| SEMAPRAX brief | 14.770 ms | unavailable |

The [execution receipt](../benchmarks/cross-language-v1/ailang/sessions/current-exchange.json) requires
both interpreters to return 1 for every original and compact executable
pair. Two inverted controls return 0. Both pinned tokenizers agree on the
following totals across twelve programs. Inputs and replies count separately.

| Runnable form | AILANG source | SEMAPRAX source | AILANG with replies | SEMAPRAX with replies |
| --- | ---: | ---: | ---: | ---: |
| Original | 7,278 | 7,476 | 7,638 | 7,512 |
| Compact | 5,370 | 5,508 | 5,730 | 5,544 |

SEMAPRAX consumes 186 fewer tokens (3.2%) for the compact exchange.
The source costs 138 more. Each clean brief reply costs 3 tokens versus
30 for AILANG's file check. The brief route leaves input association to
the caller. A 27-token guide once costs 5,571 total and repeating it per
file costs 5,868. Without matching entry points, the compact AILANG totals
5,478 and wins by 66. SEMAPRAX's locally checked preprocessing cost 2.878 s
across the twelve inputs. The AILANG whitespace control is specific to these
generated fixtures. See [#1398](https://github.com/wavect/semaprax/issues/1398).

## 2. Revision startup

[Sampling and paired trials](../benchmarks/cross-language-v1/ailang/startup/README.md) identified repeated
translation of immutable renderer programs while formatting the first
revision. The owned handoff now looks up each renderer by exact embedded
source and entry. Each cached translation must still pass two independent
derivations, full binding equality, admission and HIR checks. The handoff
still derives target evidence. Rust still compares the produced bytes.
[The contract](KERNEL-ZERO-RUNG-TWO-OWNED-HANDOFF-V1.md#reuse-of-immutable-core-translations)
explains the trust boundary.

| Full checks | Prior cold | Current cold | Prior warm | Current warm |
| --- | ---: | ---: | ---: | ---: |
| Integer literal | 330.368 ms | 269.833 ms | 0.507 ms | 0.528 ms |
| String, character, boolean, integer and operators | 508.115 ms | 260.611 ms | 1.623 ms | 1.718 ms |

[Four paired passes](../benchmarks/cross-language-v1/ailang/startup/local.json) retained identical source
digests, verified revision bytes, verdict replies and session responses.
The changes saved 18% and 49% on the two cold medians. Both warm medians
increased slightly. Cold verdicts were about 12–13 ms for both builds.
The comparison includes other parser and CLI changes. It cannot attribute
every timing difference to one optimization. See [#1395](https://github.com/wavect/semaprax/issues/1395), [#1402](https://github.com/wavect/semaprax/issues/1402) and [#1403](https://github.com/wavect/semaprax/issues/1403).

## 3. Sending a repair

AILANG's [LSP document sync](https://github.com/sunholo-data/ailang/blob/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd/internal/lsp/document_sync.go#L23-L49)
stores the last complete text on change and publishes diagnostics on save.
Our measurements use the actual AILANG file checker. The SEMAPRAX
[edit protocol](DIAGNOSTIC-WRITER-V1.md#interactive-byte-edits) keeps
one private UTF-8 buffer. The client sends an initial source, then the
previous source digest, byte range and replacement. An invalid program
becomes the next repair base. Stale digests and split code points terminate
the stream without a partial response. Every accepted frame undergoes
fresh parsing and analysis. Transport savings do not imply incremental
type checking. See [#1396](https://github.com/wavect/semaprax/issues/1396) and [#1397](https://github.com/wavect/semaprax/issues/1397).

The [local client](../benchmarks/cross-language-v1/ailang/edits/README.md) prices the complete sequence of
raw submissions and the complete framed stream. The cheaper request wins.
The client needs all snapshots locally. For an unknown next edit, choose the
interactive protocol directly. These trials introduce a type error, repair it
and change a value. The [receipt](../benchmarks/cross-language-v1/ailang/edits/local.json) includes the
initial buffer, three updates, every digest and all four replies. The
SEMAPRAX stream and the selected client route must match independent brief
checks byte for byte. The benchmark reconstructs AILANG files locally
and invokes its release checker on every state.

| Four checks, `o200k_base` | Full requests | Edit requests | Replies | Selected total |
| --- | ---: | ---: | ---: | ---: |
| Tiny AILANG | 55 | 163 | 183 | 238 |
| Tiny SEMAPRAX | 75 | 167 | 39 | 114 |
| 32 extra declarations, AILANG | 1,463 | 551 | 183 | 734 |
| 32 extra declarations, SEMAPRAX | 2,379 | 789 | 41 | 830 |

The larger SEMAPRAX case falls from 2,420 to 830 tokens including replies.
AILANG with equivalent client-side edits still costs 96 fewer tokens in that
case. The extra SEMAPRAX declarations carry explicit identities. Under
`cl100k_base` the selected totals in row order are 238, 113, 733 and 829.
The AILANG edit price represents client transport to a local adapter.
Neither measurement includes local storage, the snapshot array sent to the
client, tokenizer initialization, model inference or billing. See [#1399](https://github.com/wavect/semaprax/issues/1399),
[#1400](https://github.com/wavect/semaprax/issues/1400), [#1404](https://github.com/wavect/semaprax/issues/1404) and [#1405](https://github.com/wavect/semaprax/issues/1405).

## 4. Control dependencies at a write

The [AILANG checker](https://github.com/sunholo-data/ailang/blob/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd/internal/types/ifc_check.go#L22-L36)
propagates labels through records, calls, function values and module summaries.
Its [binary expression rule](https://github.com/sunholo-data/ailang/blob/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd/internal/types/ifc_check.go#L269-L273)
joins operand labels. [#2131](https://github.com/sunholo-data/ailang/issues/2131) and [#2591](https://github.com/sunholo-data/ailang/issues/2591) distinguish implicit flow from
explicit sink policy. We examined a particular control question. Can a file
read determine whether a later write runs, even with a constant payload?

[Filesystem review](../scripts/graph_review/FS-FLOW.md) now records a
right-hand write under `&&` as controlled by a true left operand and under
`||` by a false left operand. It tracks control over the result value
separately. Comparing snapshots exposes a polarity switch even if the
write path and payload stay fixed. Eager ordered comparisons propagate both
operands. Competing paths use the shortest deterministic witness.

The strict policy still needs the entire live inventory for a selected
function. A stale selection or unsupported form refuses. This external
analysis can include infeasible paths and excludes user calls, loops and
mutation. AILANG has broader compiler-integrated label propagation.
No filesystem capability or confidentiality proof follows from either
local experiment. See [#1390](https://github.com/wavect/semaprax/issues/1390), [#1391](https://github.com/wavect/semaprax/issues/1391) and [#1392](https://github.com/wavect/semaprax/issues/1392).

## Verification boundary

53 focused tests passed sequentially under memory monitoring. They comprise
15 filesystem cases, eight lazy-expression and four nesting regressions,
eleven checker projections and fifteen comparison-driver controls. Two
additional live client sequences and five malformed input controls passed.
The private renderer unit test was added but left unrun because the library
test build previously exceeded the local memory budget. The full gate,
release build, other hosts and a general backend proof remain unverified.
