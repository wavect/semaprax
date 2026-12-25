# AILANG review VI | What can an agent safely reuse?

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: language designers and benchmark maintainers.

20 December 2026 · [Review V](AILANG-FIFTH-REVIEW.md) · [Draft PR #1022](https://github.com/wavect/semaprax/pull/1022) · [Review issue #1367](https://github.com/wavect/semaprax/issues/1367)

An agent checking twelve independent edits should be able to reuse compiler
initialization, keep the original source locally and see the operations each
entry point can reach. This review tests those choices separately. A short
source view can save tokens while a reversible response costs more. A fast
refusal can also make a broken compiler look fast.

## Upstream evidence

We rechecked the [development tree](https://github.com/sunholo-data/ailang/tree/9fad89efdb6eb53162d8a55c8551a0a13762613b)
and the 74 open issues and pull requests. The head and the open list matched
review V. [PR #2828](https://github.com/sunholo-data/ailang/pull/2828/files)
includes model and harness changes. [PR #2849](https://github.com/sunholo-data/ailang/pull/2849)
records triage and a platform timing referral. These informed our attention
to repeatability. We tested the [v1.1.0 release](https://github.com/sunholo-data/ailang/releases/tag/v1.1.0)
at `154bc3aa5df701f331cfe7da7e44038e5060b26a`. Source links below describe
the development tree. Issue descriptions are reports by their authors.

## How wide is a shallow program?

[AILANG #2361](https://github.com/sunholo-data/ailang/issues/2361) reports
expensive collection concatenations and record literals. A separate
[callback test](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/types/typechecker_latent_depth_test.go#L11-L35)
checks whether effects remain visible through deeply nested types. These
suggest two different tests. Can a shallow program consume a depth budget by
accident? Can a deep type evade it?

Both happened in SEMAPRAX. In `pick(a < b, a < b, ...)` the parser counted
tentative generic brackets across commas. Repeated lookahead could also scan
the same suffix for every comparison. The new backwards pass marks paired
openers and the forward pass records the qualifier at each close. The index
costs one marker per token. The opener stack is bounded by the nesting check.
A chain of `fn() ->` types presented the opposite problem. Each parameter list
closed before the next return type opened. The type parser now counts recursive
edges across constructors. In focused tests, 128 nested constructors parsed,
129 failed at a located `SPX-P207` and both parser entry points agreed.
[Parser tests](../tests/language/control_flow.rs) cover canonical and graph
round trips as well as malformed qualifiers. See [#1363](https://github.com/wavect/semaprax/issues/1363),
[#1364](https://github.com/wavect/semaprax/issues/1364) and [#1365](https://github.com/wavect/semaprax/issues/1365).

The [checker experiment](../benchmarks/cross-language-v1/ailang/nesting/README.md)
uses six sizes per shape and two runs per executable. All three tools
received the same expression shapes. The modules have language-specific
declarations. Both SEMAPRAX binaries received byte-identical sources.
[#1366](https://github.com/wavect/semaprax/issues/1366)

| Shape | AILANG v1.1.0 | SEMAPRAX `c4f71721b` | SEMAPRAX `bcc046343` |
| --- | --- | --- | --- |
| 4, 64, 127 and 128 sibling comparisons | accepted | accepted | accepted |
| 129 and 160 sibling comparisons | accepted | SPX-P207 | accepted |
| 4, 64 and 127 left-associated conjunction terms | accepted | accepted | accepted |
| 128, 129 and 160 left-associated conjunction terms | accepted | SPX-P207 | SPX-P207 |

AILANG still accepts deeper flat conditions in this test. For new source,
the [checked condition generator](../scripts/conditions/README.md) takes
explicit leaves, builds shallow groups and verifies the result. Both
160-term `&&` and `||` expressions passed when grouped. The interpreter
skipped division by zero immediately after the midpoint when the preceding
leaf decided the result and reported the failure when it was reached.
Grouping added [11 tokens](../scripts/conditions/local.json) to each
319-token flat expression on both tokenizers. This opt-in generator avoids
changing existing expression identities or relaxing the guard.
[#1370](https://github.com/wavect/semaprax/issues/1370)

These small shapes isolate the boundary. We did not reproduce the large
historical AILANG workload or estimate asymptotic cost for the full check.

[AILANG #662](https://github.com/sunholo-data/ailang/issues/662) describes a
wall-clock budget changing admission across machines. The SEMAPRAX refusals
here depend on structural depth. The external test timeout is a harness
failure. It never counts as a compiler refusal.

## Two forms of batching

The [AILANG runner](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/runner/batch.go#L15-L41)
reuses a compiled result while giving each input its own runtime, effect
context and cleanup. An input becomes the sole program argument.
[Issue #2518](https://github.com/sunholo-data/ailang/issues/2518) describes
the confusing failure when a caller expects an entry parameter instead.

* **One program, many inputs.** The [hosted interpreter batch](HOSTED-COMMAND-BUDGETS-V1.md)
  takes explicit argv and stdin for every invocation and preflights all
  items before the first can execute. A checked program and admission are
  shared. Invocation state is fresh. Up to 64 items share one MiB of input,
  an explicit step allowance and an explicit released-byte ceiling.
  Per-item publication rules apply first. If an item exceeds the remaining
  aggregate output, neither channel is released and later items are marked
  `NotRun`. Fuel exhaustion also stops subsequent work. The
  [tests](../tests/useful_data/line_command_io_native.rs) exercise state after
  failure and equality at the limits. This API covers interpreter execution.
  Native and Core Wasm retain their per-invocation interfaces.
  [#1361](https://github.com/wavect/semaprax/issues/1361) and [#1362](https://github.com/wavect/semaprax/issues/1362)
* **Many independent sources.** [`check --batch-json`](DIAGNOSTIC-WRITER-V1.md#independent-source-checks-in-one-process)
  amortizes process initialization. It still parses and analyzes every
  item and computes ordinary verified revisions. The fixed logical path,
  index and exact source digest allow repeated buffers to be distinguished.
  A malformed envelope refuses the request. A program error leaves later
  sources eligible. [#1368](https://github.com/wavect/semaprax/issues/1368)
  and [#1369](https://github.com/wavect/semaprax/issues/1369)

The [process measurements](../benchmarks/cross-language-v1/ailang/nesting/local.json)
retain successes and refusals, response digests and raw elapsed times.
Of 12 sources, nine verified and three failed. Each ordered batch matched
the individual response for every input, including the three refusals.
Repeating the full experiment reproduced every field except elapsed time.

| Local observation | Separate SEMAPRAX processes | One SEMAPRAX batch |
| --- | ---: | ---: |
| First pass | 4.922 s | 0.455 s |
| Reverse lane order for individual trials | 3.529 s | 0.456 s |
| Input bytes | 17,850 | 17,989 |
| Output bytes | 1,878 | 3,283 |

The largest single SEMAPRAX observation was 1.783 s in the first pass.
The second pass still saved about 3.07 s. Batching increases response
bytes because it includes per-item identities. It helps when process
startup dominates and the client keeps that metadata locally.

Across accepted individual checks the median was 47.5 ms for the AILANG
release and 390.7 ms for this SEMAPRAX development build. Those are different
build profiles, and the accepted sets differ. Process times include the
Python wait. The direct conclusion is limited to this host and these
executables. We did not time AILANG's execution batch against a source
checker.

## Which authority would a change need?

[AILANG #2590](https://github.com/sunholo-data/ailang/issues/2590) asks for
read-only filesystem access. [#2519](https://github.com/sunholo-data/ailang/issues/2519)
reports a discrepancy between declared effects and runtime checks.
Consider [the callback registration metadata](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/builtins/cog_drain.go#L74-L128).
What a callback may do, what a function declares and what a host checks
are separate questions.

The [new review tools](../scripts/graph_review/CAPABILITY-PATHS.md) keep
module permits, root declarations and static operation witnesses separate.
Given a persistent root, they find a deterministic shortest call path to
`fs.read` or `fs.write` (create-new). They retain sites in dead branches,
exclude disconnected helpers and reject unknown call targets and unsupported
profiles. A policy change alone can create excess. For example, removing
`fs.write` from the allowed set while keeping a reachable write produces a
new excess and zero new operations. Existing excess is reported separately.
The comparison covers explicit policies over checked graphs in the supported
single-module subset. It grants no permissions and cannot establish whether a
particular path runs. [#1359](https://github.com/wavect/semaprax/issues/1359)
and [#1360](https://github.com/wavect/semaprax/issues/1360)

## What should cross the model boundary?

[Review V](AILANG-FIFTH-REVIEW.md#how-a-final-comment-changes-the-result)
showed how easily source trivia changes a formatter comparison. The
[compact views](CANONICAL-COMMENTS-V1.md#compact-source-views) keep token
lexemes and ordered comments. They check both programs, compare canonical
syntax, re-lex the candidate and reconstruct the original byte for byte.
Replay recomputes from the original and refuses stale digests. Editors can
retain source and offsets locally and send only raw text for reading.
[#1356](https://github.com/wavect/semaprax/issues/1356) and [#1357](https://github.com/wavect/semaprax/issues/1357)

[The local experiment](../benchmarks/cross-language-v1/ailang/compact-context/README.md)
uses seven prior formatting inputs, ten Kōdo fixtures and one whitespace
stress case. [The receipt](../benchmarks/cross-language-v1/ailang/compact-context/local.json)
includes complete stdout, measured by digest, bytes and tokens for each
case. [#1358](https://github.com/wavect/semaprax/issues/1358)

| Across 18 files | Bytes | cl100k_base | o200k_base |
| --- | ---: | ---: | ---: |
| Original source | 5,364 | 2,075 | 2,069 |
| Raw compact text | 3,602 | 1,491 | 1,485 |
| Compact JSON | 9,010 | 3,525 | 3,552 |
| Reversible JSON | 21,582 | 9,073 | 9,098 |
| Replay JSON | 9,136 | 3,561 | 3,588 |

Raw text saved **28.2%** on `o200k_base`. Excluding the stress case, the
other 17 files went from 1,408 to 1,084 tokens, saving **23.0%**.
A 27-token client instruction once per corpus reduces the overall saving
from 584 to 557 tokens. Repeating it per file leaves just 98 tokens saved
on the full set and costs 135 extra tokens without the stress case.
Keep the instruction reusable and the reverse edits outside the prompt.

On the four pairs that both formatters printed in review V, AILANG's
ordinary formatted sources cost 20, 38, 32 and 43 tokens, totaling 133.
SEMAPRAX's ordinary formatted sources cost 150. Its new compact views cost
21, 28, 28 and 39, totaling 116. The simplest AILANG source remains shorter.
These are different syntaxes and different projections. We did not compact
AILANG, count formatter refusals as zero, measure model accuracy or estimate
provider billing.

## Verification and reproduction

The focused work covered 37 distinct tests. Repeated runs count once.
The benchmarks linked above are separate observations. For the Rust cases,
select one harness and one filter per invocation. For the Python cases, use
the individual test modules in the linked directories and set `SPX` to an
absolute path for live compiler tests.

| Scope | Cases | What was exercised |
| --- | ---: | --- |
| `language` | 8 | Two nesting tests and six existing depth, comparison, function, record and variant controls |
| `projections` | 5 | Two compact editor cases and three CLI batch cases including a 4 MiB overflow |
| `useful_data` | 9 | Hosted command admission, isolation, steps, operation budgets and publication |
| [Filesystem analysis](../scripts/graph_review/CAPABILITY-PATHS.md) | 7 | Graph refusal, collisions, shortest paths, replay and policy deltas |
| [Source costs](../benchmarks/cross-language-v1/ailang/compact-context/README.md) and [checker comparisons](../benchmarks/cross-language-v1/ailang/nesting/README.md) | 5 | Reverse edits, source drift, diagnostic controls and ordered response matching |
| [Condition generation](../scripts/conditions/README.md) | 3 | Input bounds, CLI checks and interpreter outcomes for both operators |

The local runs used one job at a time with memory and swap monitoring. No
full quality gate, release-to-release performance comparison, hosted CI
certification or whole-backend equivalence result is implied.
