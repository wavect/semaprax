# AILANG XVI | Checked help at a call site

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: language designers and benchmark maintainers.

On `compute(1, 2)` the SEMAPRAX editor identified `right` as the active
parameter, displayed both argument names and offered `compare` as a
replacement after rechecking the edited group. AILANG v1.1.0 returned
`-32601` for all three requests. Combining two argument queries reduced
SEMAPRAX's input plus output by **47.5% or 48.0%** on this example.

[Reproduce the probes](../benchmarks/cross-language-v1/ailang/assistance/README.md) · [Editor setup](../scripts/editor_lsp/README.md#call-assistance) · [Protocol](EDITOR-CALL-SITES-V1.md#call-assistance-in-explicit-groups)

## What the upstream work tells us

The [development revision](https://github.com/sunholo-data/ailang/tree/c7a31ef09a0e2afaf5661e3dd98534db804cd650)
contained the Wave 4 fixes. The 67 open entries we inspected included three
pull requests. We used the code and issue reports to choose failure cases.
The live results below use [AILANG v1.1.0](https://github.com/sunholo-data/ailang/releases/tag/v1.1.0)
and the [prior SEMAPRAX direct-call compiler](../benchmarks/cross-language-v1/ailang/modules/local.json)
with the new adapter.

| Upstream finding | Decision and test in SEMAPRAX |
| --- | --- |
| [Initialization](https://github.com/sunholo-data/ailang/blob/c7a31ef09a0e2afaf5661e3dd98534db804cd650/internal/lsp/server.go#L104-L136) advertises hover, navigation, symbols and quick fixes. The fallback handlers for [completion](https://github.com/sunholo-data/ailang/blob/c7a31ef09a0e2afaf5661e3dd98534db804cd650/internal/lsp/unimplemented.go#L76-L81) and [signature help](https://github.com/sunholo-data/ailang/blob/c7a31ef09a0e2afaf5661e3dd98534db804cd650/internal/lsp/unimplemented.go#L133-L135) report unavailable methods. | Probe unadvertised methods as well. Record actual errors, nulls and answers separately. Check the returned target, range and argument, even on protocol success. |
| [Hover](https://github.com/sunholo-data/ailang/blob/c7a31ef09a0e2afaf5661e3dd98534db804cd650/internal/lsp/hover.go#L75-L113) runs the pipeline and searches interface exports by name. It can fall back to a name when type information is missing. [References](https://github.com/sunholo-data/ailang/blob/c7a31ef09a0e2afaf5661e3dd98534db804cd650/internal/lsp/references.go#L35-L80) start with a spelling from a position index. | Use the checked call's persistent target to find the declaration. Display the alias in the call label and the provider ID in documentation. Change one provider parameter without editing the caller and require fresh hints. |
| [#2618](https://github.com/sunholo-data/ailang/issues/2618) reproduces a failure in the second argument where a zero-based index and an internal declaration number make diagnosis harder. [#934](https://github.com/sunholo-data/ailang/issues/934) reports long cascades after a single parse failure. | Display names beside arguments and select the inner call's parameter. Invalidate help on a broken group. A failed parse still needs compiler diagnostics. Parameter hints are available only on accepted input. |
| [PR #2853](https://github.com/sunholo-data/ailang/pull/2853) covers differences across front ends, aliases, effects and callbacks. [#2377](https://github.com/sunholo-data/ailang/issues/2377) distinguishes referencing an imported function from invoking it. | Hold the checking profile constant through every replacement. Compare the entire shifted inventory, including owners, unaffected sites and import identities. Do not treat an equal signature as proof of equal behavior. |
| [PR #2828](https://github.com/sunholo-data/ailang/pull/2828) studies the interaction between model, language and harness. [PR #2849](https://github.com/sunholo-data/ailang/pull/2849) records a recurring Windows timing failure. | Pin binaries, adapter and tokenizer inputs. Reverse execution order and compare every frame digest. Keep raw timings separate. This local two-round sample cannot establish latency leadership. |

## Three editor questions

We used one saved AILANG file with two local functions and two unsaved
SEMAPRAX modules. Both clients asked about the second argument, requested
hints over the call, and asked for completion after `com`. In SEMAPRAX
the visible name `compute` refers to `core.score`, and `app.compare` is
local. The SEMAPRAX provider ID, type spellings and alternate binding
are part of the test. The fixtures have different initialization costs.

| Method | SEMAPRAX checked reply | Request bytes per server | SEMAPRAX reply bytes | AILANG reply bytes |
| --- | --- | ---: | ---: | ---: |
| Signature help | `compute(left: i64, right: i64) -> i64`, slot 1 | 295 | 253 | 109 |
| Inlay hints | `left:` and `right:` at argument starts | 330 | 228 | 109 |
| Completion | Replace the whole `compute` token with `compare` | 292 | 220 | 109 |

The complete AILANG session sent 1,909 bytes and received 1,009. SEMAPRAX
sent 2,629 and received 2,688. AILANG's three error replies cost less than
the useful results. Comparing those totals as if the tasks succeeded on
both sides would misstate the outcome. URI lengths affect the totals.

## When batching pays

The [CLI example](../benchmarks/cross-language-v1/ailang/assistance/README.md#query-two-arguments) asks
about the two argument positions separately, then together. The same
ordered module bytes are supplied once per request. A batch carries a single
request digest, one provider and one call. The answer vector retains both
slots. Counts include the JSON and LF on each side.

| Submission | Input bytes | Output bytes | cl100k_base input + output | o200k_base input + output |
| --- | ---: | ---: | ---: | ---: |
| Two separate processes | 680 | 382 | 222 + 186 = 408 | 224 + 184 = 408 |
| One batch | 348 | 197 | 115 + 99 = 214 | 116 + 96 = 212 |

This measures repeated SEMAPRAX requests. It does not measure model
accuracy or a token advantage over an AILANG implementation of the same
task. A single query still pays for the source and digest. A resident
editor already has the source, so its request costs follow a different model.

## Evidence and limits

The [first capture](../benchmarks/cross-language-v1/ailang/assistance/local.json) and [repeat](../benchmarks/cross-language-v1/ailang/assistance/replay.json)
match after removing per-case timing fields. We checked the recorded
tool hashes, exact example request and response bytes, and replayed the
wire sequence in both language orders. The 103 editor tests included live
UTF-8 and UTF-16 paths. Three benchmark controls exercised corrupt replies
and replay drift. Ruff passed on the changed Python files.

The adapter reads explicit scalar spellings in accepted source. It cannot
complete an unfinished program. Replacements need compiler acceptance,
but a different function may have different contracts or effects. Only the
first 16 matching alternatives are checked. The comparison covers one
local machine. It makes no claim about all of AILANG or production backends.

A separate single-job Rust metadata check of the projections harness was
stopped by the memory monitor at 45% reported free memory. Swap stayed
at 0.25 MB. The optional module review compiler, its callback test and
mapped workspace errors were unverified at capture time. The earlier issues
[#1515](https://github.com/wavect/semaprax/issues/1515), [#1516](https://github.com/wavect/semaprax/issues/1516), [#1517](https://github.com/wavect/semaprax/issues/1517), [#1518](https://github.com/wavect/semaprax/issues/1518) and [#1519](https://github.com/wavect/semaprax/issues/1519) were resolved in the [compiler follow-up](VERA-REVIEW.md#compiler-follow-up).
The full quality gate and the changed route were excluded.

## Branch work

- [#1532](https://github.com/wavect/semaprax/issues/1532), [#1533](https://github.com/wavect/semaprax/issues/1533), [#1534](https://github.com/wavect/semaprax/issues/1534) and [#1535](https://github.com/wavect/semaprax/issues/1535) cover scalar signatures, nested arguments, active parameters and hints.
- [#1536](https://github.com/wavect/semaprax/issues/1536), [#1537](https://github.com/wavect/semaprax/issues/1537) and [#1538](https://github.com/wavect/semaprax/issues/1538) cover visible alternatives, compiler rechecks and group lifecycle.
- [#1539](https://github.com/wavect/semaprax/issues/1539), [#1540](https://github.com/wavect/semaprax/issues/1540) and [#1541](https://github.com/wavect/semaprax/issues/1541) cover compact argument context, batch reuse and live stdio.
- [#1542](https://github.com/wavect/semaprax/issues/1542), [#1543](https://github.com/wavect/semaprax/issues/1543) and [#1544](https://github.com/wavect/semaprax/issues/1544) cover comparative probes, replay controls and this review.
