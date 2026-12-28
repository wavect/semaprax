# AILANG review VII | The cost of checking an edit

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: language designers and benchmark maintainers.

20 December 2026 · [Review VI](AILANG-SIXTH-REVIEW.md) · [Draft PR #1022](https://github.com/wavect/semaprax/pull/1022) · [#1383](https://github.com/wavect/semaprax/issues/1383)

On nine small runnable programs, compact AILANG **source** used 111 fewer
tokens than compact SEMAPRAX. With one check reply per program, SEMAPRAX
used **132 fewer tokens**. The clean reply accounts for the switch. When
choosing an interface for an agent, first decide who keeps the source and
whether the next operation needs an independently identifiable revision.

## Evidence and scope

We revisited the [development tree](https://github.com/sunholo-data/ailang/tree/9fad89efdb6eb53162d8a55c8551a0a13762613b)
and screened 74 open issues and pull requests. The head matched review VI.
[PR #2828](https://github.com/sunholo-data/ailang/pull/2828/files) combines
language, model and harness work. The updated [PR #2849](https://github.com/sunholo-data/ailang/pull/2849)
records triage iterations 103 and 104, Windows timing concerns and nine open
decisions. Both reinforce the need to identify the harness and avoid timing
thresholds from one machine. We treated issues as hypotheses. All AILANG
executions used [v1.1.0](https://github.com/sunholo-data/ailang/releases/tag/v1.1.0)
at [154bc3a](https://github.com/sunholo-data/ailang/commit/154bc3aa5df701f331cfe7da7e44038e5060b26a).
The local receipts record both executable digests and the driver versions.

## Which interface should an agent use?

AILANG reports [#2530](https://github.com/sunholo-data/ailang/issues/2530) and [#2558](https://github.com/sunholo-data/ailang/issues/2558) describe differences between interactive
and CLI type checking. SEMAPRAX now sends interactive frames through the
same standalone parse and HIR checks as one-shot batches. Each array is
independent. A source error leaves the session available. Malformed framing
or an exhausted budget ends it before emitting a partial frame.

| Need | Use after `semaprax check` | What the caller keeps |
| --- | --- | --- |
| Identify a checked revision | `--batch-json` | Successful revision and source digest |
| Bind ordered diagnostics to exact input | `--verdict-json` | Original JSON request and its digest |
| Decide whether to retry one edit | `--brief-json` | Exact raw input and exclusive request association |
| Send multiple rounds | `--session-json` with optional `--verdict-json` | One response per frame in order |

The [reply contract](DIAGNOSTIC-WRITER-V1.md#choose-a-check-reply) retains
warnings on successful checks. Brief results omit help and identity.
A clean `[0]` plus LF is three tokens and grants no approval. The
[session limits](DIAGNOSTIC-WRITER-V1.md#interactive-source-checks) are
64 frames, 128 sources, 8 MiB received and 16 MiB returned. The 4 MiB
per-response limit still applies. See [#1379](https://github.com/wavect/semaprax/issues/1379), [#1380](https://github.com/wavect/semaprax/issues/1380) and [#1385](https://github.com/wavect/semaprax/issues/1385).

### Time to a usable result

The [driver](../benchmarks/cross-language-v1/ailang/sessions/README.md) rotates cold checks across four
passes. The [observations](../benchmarks/cross-language-v1/ailang/sessions/local.json) include 12 paired
shapes, plus a warning, a parse failure and multiple unresolved names for
SEMAPRAX. Both tools accepted six widths and three depths. AILANG also
accepted flat conjunctions of lengths 128, 129 and 160 where SEMAPRAX
returned `SPX-P207`. Those three refusals never enter the latency comparison.

| Tool and reply | Cold median across 36 shared successes | First session reply, four passes | Later median across 32 shared successes |
| --- | ---: | ---: | ---: |
| AILANG `check --json` | 26.303 ms | unmeasured | unmeasured |
| SEMAPRAX full batch of one | 347.426 ms | 334–345 ms | 12.023 ms |
| SEMAPRAX verdict | 14.963 ms | 8.5–10.5 ms | 7.720 ms |
| SEMAPRAX brief | 15.009 ms | unavailable | unavailable |

Skipping canonical revision output cuts cold latency for callers that only
need diagnostics. A persistent full session amortizes its expensive first
response. Cold wall time includes launch and completion and excludes fixture
creation. A session frame ends at the response LF. The AILANG release read
files and the SEMAPRAX development build read stdin on one Mac. These
measurements cannot isolate compiler speed or predict runtime throughput.

AILANG issue [#2603](https://github.com/sunholo-data/ailang/issues/2603) asks for per-call usage visibility in speech APIs.
We applied the accounting principle to compiler exchanges. Here are all
15 SEMAPRAX checks under `o200k_base` including failures and warnings.

| Delivery | Input | Replies | Total |
| --- | ---: | ---: | ---: |
| 15 full one-shot calls | 7,604 | 1,983 | 9,587 |
| 15 verdict calls | 7,604 | 1,305 | 8,909 |
| 15 brief calls | 7,527 | 205 | 7,732 |
| One full array | 7,590 | 1,759 | 9,349 |
| One verdict array | 7,590 | 487 | 8,077 |

The single array saves 72.3% on replies and 13.6% overall by switching
from full to verdict. The verdict shares one request digest across all items.
The standalone type-error case only falls from 171 to 165 reply tokens.
These are tokenizer counts, independent of model pricing. See [#1381](https://github.com/wavect/semaprax/issues/1381) and [#1382](https://github.com/wavect/semaprax/issues/1382).

### How changing the experiment changes the result

The [exchange receipt](../benchmarks/cross-language-v1/ailang/sessions/exchange.json) counts raw source
and one reply per common success using AILANG `check --json` and SEMAPRAX
`check --brief-json`. The two recorded tokenizers, `cl100k_base` and
`o200k_base`, agree on these totals.

| Nine source submissions plus replies | AILANG | SEMAPRAX | SEMAPRAX minus AILANG |
| --- | ---: | ---: | ---: |
| Original fixtures | 6,396 | 6,507 | +111 |
| Both compact | 4,515 | 4,572 | +57 |
| Both runnable | 6,594 | 6,507 | −87 |
| Both runnable and compact | 4,704 | 4,572 | −132 |

The original AILANG module exports a predicate. SEMAPRAX already provides
`main`. Adding the corresponding AILANG entry point switches the sign on
every compact pair, from +8 to −13 per width and +3 to −18 per depth.
Both interpreters returned 1 for all nine runnable pairs in both forms and
0 for a reversed comparison and a false conjunct. Run output cost two
tokens on each side per execution and is separate from checking.

Compact runnable sources alone cost 4,434 and 4,545 tokens respectively.
Nine clean replies cost 270 and 27. The 2.8% combined saving depends on
the smaller reply and the caller retaining the input. Adding a reusable
27-token SEMAPRAX instruction once costs 4,599 total. Repeating it per
file costs 4,815 and loses the advantage.

The AILANG whitespace control requires the generated grammar, identical
tokens and unchanged checker output. SEMAPRAX also rechecks canonical
revision equality. Local SEMAPRAX compression took 3.080 seconds total
(median 337 ms), excluding separate validation calls. Cache compact source
when reusing it. Compressing a single edit before checking can cost much
more time than checking it directly. See [#1386](https://github.com/wavect/semaprax/issues/1386), [#1388](https://github.com/wavect/semaprax/issues/1388) and [#1389](https://github.com/wavect/semaprax/issues/1389).

## When an error needs a declaration

AILANG [#2618](https://github.com/sunholo-data/ailang/issues/2618) describes the [declaration wrapper](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/pipeline/pipeline_module_compile.go#L206-L215)
and parameter numbering. [#2302](https://github.com/sunholo-data/ailang/issues/2302) reports numeric constraints obscuring
literal mismatches. We tested the [same three mistakes and their valid controls](../benchmarks/cross-language-v1/ailang/declarations/README.md).
The [release replies](../benchmarks/cross-language-v1/ailang/declarations/local.json) all carried `ERROR`
with coordinates inside the message. The second argument was called
parameter 1, the arity message included `TC_ARITY_001` and the integer
in a Boolean field produced a missing `Num[bool]` instance.

| Rejected edit | AILANG JSON | SEMAPRAX JSON | SEMAPRAX explain | Local declaration evidence |
| --- | ---: | ---: | ---: | --- |
| Wrong second argument | 101 | 57 | 226 | `SPX-T205`, callee and one-based parameter |
| Extra argument | 121 | 54 | 246 | `SPX-T204`, excess argument and parameter spans |
| Wrong field initializer | 131 | 54 | 240 | `SPX-T215`, persistent field ID and both spans |

Ordinary error replies total 353 vs 165 `o200k_base` tokens. The richer
page costs 712. Valid control replies cost 30 vs 54 tokens per ordinary
check. Start with a brief check and request [editor explanation](CANONICAL-COMMENTS-V1.md#bounded-diagnostic-pages)
when the declaration matters. The tool also distinguishes missing arguments.
It only attaches unambiguous supported local context and drops optional
context before the diagnostic under tight budgets. See [#1374](https://github.com/wavect/semaprax/issues/1374), [#1375](https://github.com/wavect/semaprax/issues/1375),
[#1378](https://github.com/wavect/semaprax/issues/1378) and [#1384](https://github.com/wavect/semaprax/issues/1384).

## Which filesystem writes depend on a read?

AILANG has a [compiler information-flow pass](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/types/ifc_check.go#L10-L39)
for labeled values and sinks. [#2591](https://github.com/sunholo-data/ailang/issues/2591) asks for opt-in sink policies and
[#2131](https://github.com/sunholo-data/ailang/issues/2131) discusses implicit flow. Running `ailang check --json` on the
upstream [explicit probe](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/docs/limitation_probes/ifc_explicit_flow_control.ail)
rejected a secret argument to a forbidden sink (exit 1). The
[implicit probe](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/docs/limitation_probes/ifc_implicit_flow.ail)
passed when a secret selected between literals (exit 0).

SEMAPRAX's [filesystem review](../scripts/graph_review/FS-FLOW.md) asks
a narrower question outside the compiler. A caller identifies reads and
writes in one checked function. The analysis reports direct dependencies
on path, payload or lengths, choices affecting argument values and conditions
controlling whether a write occurs. A comparison binds both snapshots and
uses caller-paired site labels to show added and removed flows. The opt-in
`--deny-flow` mode requires a complete live inventory for the selected root.
Exit 0 means no modeled witness, 1 means a witness and 2 means refusal.
Stale or partial policies cannot silently pass.

This analysis can include dead branches. Calls to user functions, loops,
mutation and unsupported graph shapes refuse. It neither models every sink
nor proves confidentiality. The two AILANG probes test a different language
mechanism. See [#1371](https://github.com/wavect/semaprax/issues/1371), [#1372](https://github.com/wavect/semaprax/issues/1372), [#1373](https://github.com/wavect/semaprax/issues/1373) and [#1387](https://github.com/wavect/semaprax/issues/1387).

## Reading interleaved integer fields

AILANG [#2592](https://github.com/sunholo-data/ailang/issues/2592) describes the gap between [packed float arrays](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/std/array.ail#L157-L179)
and integer fields embedded in records. [SEMAPRAX bytes](../std/bytes/README.md)
now reads signed 64-bit words and indexed unsigned 32-bit or signed
64-bit fields in both byte orders. A signed high limb keeps the minimum
integer representable throughout conversion. For a nonempty layout, check
the first word fits, then require
`count - 1 <= (length - offset - width) / stride` before multiplying.
Positive stride and width are mandatory even for an empty layout.
Each read borrows the existing view and returns one value. Bulk array
materialization and throughput were outside the experiment. See [#1376](https://github.com/wavect/semaprax/issues/1376) and [#1377](https://github.com/wavect/semaprax/issues/1377).

## Verification boundary

47 focused checks covered six library and catalog cases including interpreter,
native C11 and Wasm examples and conformance, twelve editor cases, eight
checker cases, twelve filesystem cases and nine benchmark controls.
We repeated all three live comparison drivers and compared the deterministic
fields. Checks ran sequentially under memory monitoring. The full gate,
cross-host timing and general backend correctness remain unverified here.
