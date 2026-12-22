# What does a burst of edits cost?

Status: Comparative review.

Audience: editor developers and agents choosing diagnostic profiles.

21 December 2026 · [Prior review](INTENT-EDITOR-REVIEW.md) · [Reproduce](../benchmarks/cross-language-v1/intent/BURSTS.md) · [Wire records](../benchmarks/cross-language-v1/intent/bursts.json) · [Local times](../benchmarks/cross-language-v1/intent/burst_times.json)

Six edits cost **761 tokens** with ranged changes and one request for
short locations, versus **1,688** with Intent. A client that needs full
SEMAPRAX diagnostic data can still use ranged changes and one delayed
publication for **1,479** tokens. Both savings depend on the client.
Sending six whole files erased the advantage even with the shortest reply.

## What we learned from Intent

We checked [Intent c8933f0](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/README.md), its
[editor design](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/docs/decisions/0032-lsp-v1-surface.md), and its
[open issue](https://github.com/lhaig/intent/issues/1) about a directory
listing. There were no [open pull requests](https://github.com/lhaig/intent/pulls)
at review time. The key decisions appear in the implementation.

- Intent [receives complete documents](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/lsp/server.go#L178-L271).
  The client can send the next buffer without computing positions. That
  simplicity costs bytes for small edits. Intent separates verification
  on save from routine analysis. The measurements below contain no saves.
- Its [per-document timer](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/lsp/diagnostics.go#L13-L61)
  restarts after each change. The [upstream tests](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/lsp/diagnostics_test.go)
  check that a rapid series can become one publication. The 150 ms quiet
  period buys stability while typing. A continuous stream can keep moving
  the deadline.
- Intent [collects syntax lint even after checker errors](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/internal/lsp/diagnostics.go#L63-L126)
  when parsing succeeds. That can help while a program is incomplete.
  SEMAPRAX needs resolved facts for usage and checked repairs. It keeps
  ordinary errors visible and withholds that advisory evidence until
  checking succeeds. Finding counts measure different rule sets.

The [previous comparison](INTENT-EDITOR-REVIEW.md) measured individual
messages. It left two costs hidden. A valid changed document started a
second compiler for lint. Full replacements also repeated nearly all
the input even when only one identifier changed.

## What changed

The [resident checker](../scripts/editor_lsp/INTERACTIVE.md) accepts
one [request for the verdict and lint](DIAGNOSTIC-WRITER-V1.md#standalone-editor-requests).
One analysis supplies both. The adapter verifies the request digest,
source, spans and warning count. It rejects malformed evidence. Missing
advisory evidence on success is explicit. Fix previews remain independent.

A host can separately delay checks. The adapter applies every range
immediately to the latest candidate. It checks the last version after
a quiet period, or schedules it after four periods of continuous edits.
Reads flush pending changes. Save synchronizes one document, close
discards it and shutdown cancels outstanding work. Comparisons refer to
the previous checked revision. Choose immediate checking when errors in
intermediate states matter.

## Six edits on live connections

We opened the five-function [Intent](../benchmarks/cross-language-v1/intent/lint.intent)
and [SEMAPRAX](../benchmarks/cross-language-v1/intent/lint.spx) examples.
After three individual comment edits we sent versions 5 through 10
back to back. Odd versions introduce an unresolved name. Even versions
restore it. A trailing comment identifies each revision. The ranged
client sends two edits per update using the negotiated synchronization
mode. The [offline test](../benchmarks/cross-language-v1/intent/test_edit_bursts.py)
independently reconstructs each intermediate source using UTF-16 offsets.

We count complete LSP frames in each direction including headers,
tokenized separately. These figures cover only the burst on an open
connection. They exclude initialization, warm-up, close, internal
compiler traffic and any later request for full evidence.

| Mode | Replies | Reply bytes | Sent o200k | Received o200k | Total o200k | Total cl100k |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Intent, whole files | 1 | 829 | 1,464 | 224 | 1,688 | 1,682 |
| File or resident, immediate | 6 | 9,366 | 1,626 | 3,086 | 4,712 | 4,694 |
| Whole files, delayed push (25 or 150 ms) | 1 | 2,655 | 1,626 | 862 | 2,488 | 2,481 |
| Whole files, short pull | 1 | 299 | 1,674 | 96 | 1,770 | 1,764 |
| Ranges, delayed push (150 ms) | 1 | 2,655 | 617 | 862 | 1,479 | 1,472 |
| Ranges, short pull | 1 | 299 | 665 | 96 | 761 | 755 |

The two immediate paths published identical messages, alternating one
error with seven warnings. Both delayed push modes delivered the final
seven findings with full metadata. Intent delivered four warnings.
The short pull requests `semaprax/lintLines` once under a 150 ms delay
and includes its cost. It returns locations without full explanatory
text or edit data. Ranges saved 1,009 input tokens in either SEMAPRAX
profile. The final replies matched their whole-file counterparts exactly.

## Where time went

Local medians in milliseconds use three rounds with rotating launch
order. First response includes process launch, initialization and the
first document. Warm uses nine single changes. Burst measures from
sending the first edit to receiving the final expected frame. These
are end-to-end client observations on this host with the private debug
SEMAPRAX build and local Go build. They include protocol work and waits.
They do not isolate compiler speed or predict release performance.

| Mode | First response | Warm edit | Burst |
| --- | ---: | ---: | ---: |
| Intent | 159.44 | 152.88 | 152.87 |
| File lint | 337.09 | 273.66 | 816.11 |
| Resident immediate | 280.64 | 3.59 | 11.42 |
| Push after 150 ms | 269.57 | 174.82 | 171.85 |
| Push after 25 ms | 284.82 | 39.98 | 43.25 |
| Short pull | 286.50 | 3.72 | 3.75 |
| Ranges and push after 150 ms | 280.90 | 173.83 | 175.33 |
| Ranges and short pull | 288.74 | 3.59 | 3.64 |

Intent opened faster and also beat the matched 150 ms push timer.
A short pull forces analysis immediately. Intent's 152.87 ms includes
its deliberate 150 ms wait. The clearest comparison for the compiler
change is within SEMAPRAX. With the same six publications, resident
checking reduced the burst from 816.11 to 11.42 ms. A client that
requires every revision pays for all six replies.

## First open with an optimized compiler

A [second experiment](../benchmarks/cross-language-v1/intent/FIRST_REVIEW.md)
rebuilt the ordinary CLI with the repository's private LLVM O1 library
profile. The [build record and timings](../benchmarks/cross-language-v1/intent/first_review.json)
include both binaries' identities through the pinned development archive
and the new build manifest. Every LSP frame and token count matched the
first experiment. The comparison reconstructed the dependent replay
digests with the new CLI identity and required exact archive agreement.

| Mode | First response (ms) | Warm edit (ms) | Burst (ms) |
| --- | ---: | ---: | ---: |
| Intent, repeated control | 159.70 | 152.78 | 152.64 |
| File lint | 268.72 | 213.94 | 642.81 |
| Resident immediate | 202.43 | 2.45 | 8.35 |
| Push after 150 ms | 202.32 | 169.41 | 171.73 |
| Push after 25 ms | 212.40 | 39.01 | 41.02 |
| Short pull | 211.25 | 2.41 | 2.46 |
| Ranges and push after 150 ms | 200.71 | 172.44 | 171.48 |
| Ranges and short pull | 215.85 | 2.60 | 2.69 |

The first immediate resident result improved by 78.21 ms. It still
trailed Intent by 42.73 ms. Delaying push by the same 150 ms retained
an additional cost of about 19 ms here. A client waiting for the
answer can use an explicit pull. That choice trades the editor's
automatic quiet period for a client-selected synchronization point.

A separate probe used the compiler directly through its worker, with
three fresh processes per build. Median durations include validation.

| Build | Launch and ordinary verdict (ms) | First checked review (ms) | Repeated review (ms) |
| --- | ---: | ---: | ---: |
| Development | 10.65 | 231.37 | 3.58 |
| Private optimized | 9.12 | 145.91 | 2.24 |

The first review does substantial work even when a verdict has already
warmed the compiler. Sampling the development process showed
[canonical revision formatting](../src/graph/revision_digest.rs) entering
the [checked renderer handoff](../src/kernel_zero/rung_two_owned_handoff.rs)
during first use. These measurements do not assign all first-use cost
to that component. Both builds kept the checked revision and produced
the same review. The optimized library uses panic abort and disables
debug assertions while retaining overflow checks. These numbers apply
only to the tested private profile.

## Evidence and limits

The driver first replays the prior study's 54 responses and checks the
earlier Thera observations. It then compares five existing lint profiles
against the resident checker across 42 responses, including checked
repairs, invalid source, unchanged pulls and stale requests. All three
timed rounds must agree on frames and token costs. Timing samples stay
outside the deterministic archive. The guide links the exact commands.

This is one small document pair on local pipes. It does not measure
whole-project performance, solver work, network latency or model task
success. A shorter reply can still cost more if the next step requires
another query. Use full pushes for actionable diagnostics, short pulls
for triage and immediate mode for per-revision audit.

## OPT issues

- [#2169](https://github.com/wavect/semaprax/issues/2169) Check diagnostics and lint from one resolved unsaved source
- [#2170](https://github.com/wavect/semaprax/issues/2170) Use a single resident compiler round trip for checked editor lint
- [#2171](https://github.com/wavect/semaprax/issues/2171) Bind resident editor lint to exact request and source bytes
- [#2172](https://github.com/wavect/semaprax/issues/2172) Expose explicit host settings for resident and delayed standalone checking
- [#2173](https://github.com/wavect/semaprax/issues/2173) Verify fused receipts before exposing editor evidence
- [#2174](https://github.com/wavect/semaprax/issues/2174) Compare both language servers on real edit bursts
- [#2175](https://github.com/wavect/semaprax/issues/2175) Keep source errors and advisory overflow distinct in resident lint
- [#2176](https://github.com/wavect/semaprax/issues/2176) Wake editor analysis at bounded deadlines on idle stdin
- [#2177](https://github.com/wavect/semaprax/issues/2177) Preserve incremental edit semantics during diagnostic bursts
- [#2178](https://github.com/wavect/semaprax/issues/2178) Preserve compiler status across mixed resident editor requests
- [#2179](https://github.com/wavect/semaprax/issues/2179) Quantify resident and coalesced editor feedback cost
- [#2180](https://github.com/wavect/semaprax/issues/2180) Enforce session limits and mode isolation on editor lint
- [#2181](https://github.com/wavect/semaprax/issues/2181) Coalesce pending edits independently for each document
- [#2182](https://github.com/wavect/semaprax/issues/2182) Make reads and saves synchronization barriers
- [#2183](https://github.com/wavect/semaprax/issues/2183) Keep resident transport failures distinct from unavailable lint
- [#2184](https://github.com/wavect/semaprax/issues/2184) Differentially replay immediate and resident editor behavior
- [#2185](https://github.com/wavect/semaprax/issues/2185) Prove parity for mixed compiler sessions and standalone lint
- [#2186](https://github.com/wavect/semaprax/issues/2186) Maintain historical replay through the editor upgrade
- [#2187](https://github.com/wavect/semaprax/issues/2187) Provide deterministic ordering and explicit cancellation of delayed work
- [#2188](https://github.com/wavect/semaprax/issues/2188) Publish the seventh Intent comparison and reproduce the observations
- [#2189](https://github.com/wavect/semaprax/issues/2189) Track lint changes between actually checked snapshots
- [#2190](https://github.com/wavect/semaprax/issues/2190) Test burst scheduling under partial frames and backpressure
- [#2191](https://github.com/wavect/semaprax/issues/2191) Exercise resident checker lifetime and isolation
- [#2192](https://github.com/wavect/semaprax/issues/2192) Verify live editor burst behavior and shutdown
- [#2193](https://github.com/wavect/semaprax/issues/2193) Measure both directions using negotiated incremental changes
- [#2194](https://github.com/wavect/semaprax/issues/2194) Verify ranged bursts preserve the same terminal diagnostics and revision
- [#2195](https://github.com/wavect/semaprax/issues/2195) Measure the first open with a freshly optimized compiler
- [#2196](https://github.com/wavect/semaprax/issues/2196) Require exact editor parity across builds
- [#2197](https://github.com/wavect/semaprax/issues/2197) Isolate the first checked review and publish the comparison
