# Reducing repeated work in Project refresh

Status: Comparative review.

Audience: compiler and agent tooling contributors.

20 December 2026 · [Prior review](RATTLE-EIGHTEENTH-REVIEW.md) · [Service invariants](PERSISTENT-INCREMENTAL-SEMANTIC-SERVICE-V1.md#incremental-refresh-and-adoption)

The previous 100-caller shared edit took 515.715 ms in one smoke sample.
We used that observation to choose a workload. A new experiment compares
two compilers over the same requests, excludes warmup and requires
byte-identical replies before comparing time.

## Lessons from Rattle

[Upstream main](https://github.com/anthropics/rattle/commit/3237c1496bb7566637d2bacf51c67d8c984d4e56)
remained unchanged. This pass screened 100 open issues and 100 open PRs
ordered by recent activity and inspected five patches. These proposals
offer techniques to evaluate. Their reported multipliers belong to
different workloads and machines.

| Patch | Transfer to SEMAPRAX |
| --- | --- |
| [#259](https://github.com/anthropics/rattle/pull/259) retains facts discovered while loading modules and avoids collecting edit identities once a complete resolve is inevitable. | The entry program already exists before the Project selects Web roots. Borrow it within the same invocation. No cross-revision cache key is needed. |
| [#219](https://github.com/anthropics/rattle/pull/219) moves proof readings and retains the first matching row when building an index. | Move each selected function out of the owned inventory. Preserve declaration checks, identity backing and the original stable-ID iteration order. |
| [#127](https://github.com/anthropics/rattle/pull/127) avoids materializing children for every term. | The JSON service has already parsed and allocated the input. Move the array and strings directly to the frontend. |
| [#226](https://github.com/anthropics/rattle/pull/226) screens for exact marker suffixes before splitting text. | Reject unrelated IDs before linear builtin catalogue walks. Keep the complete ordered scan for every possible match. |
| [#105](https://github.com/anthropics/rattle/pull/105) proposes a bounded positive shortcut for reordered factors with a fallback to the ordinary checker. | Project reuse has a narrower condition. Only use the entry produced from this same held graph, profile and dependency mode. Retain the independent Web linker and its cleanup and HIR checks. No proof result is cached. |

## Where the time went

For each binary a separate four-second macOS `sample` session requested
a stack every 2 ms while the retained service processed alternating
shared and repaired helper edits on the 100-caller Project. The previous
binary was present at the [preceding branch state](https://github.com/wavect/semaprax/commit/6f4878caa69a0b5aaf90d3269931d9b99d260827).
The table counts sampled stacks on the service thread. Calls nest and
these counts must not be added together. The services can complete a
different number of edits in each sampling window. Use the paired
measurements below for per-edit costs.

| Frame | Previous samples | Candidate samples |
| --- | ---: | ---: |
| `refresh_owned_sources` | 1,330 | 1,333 |
| `ProjectFrontendCache::build` | 1,261 | 1,240 |
| `finish_build` | 1,051 | 972 |
| Cleanup `validate_program_context` | 805 | 795 |
| `into_project_semantic_parts` | 597 | 433 |
| `linked_project_program` | 396 | 218 |
| `derive_generation` | 66 | 90 |

The largest opportunity was inside Project construction. Caching only
the final invalidation list or changing how the client reads JSON could
not remove the duplicate linking.

## Changes and invariants

* [#1122](https://github.com/wavect/semaprax/issues/1122) updates the
  [Project linker](../src/workspace_graph.rs). Previously the entry was
  linked once for the Project and again as the basis for ordinary Web
  selection. Selection now borrows the first result. Owned and stream
  routes retain their specialized selection. Before consuming inventory
  rows we retain the exact key for a single command root. Duplicates,
  missing roots and mismatched declaration facts still fail. Agent
  attachment, test linking and final validation remain independent.
* [#1123](https://github.com/wavect/semaprax/issues/1123) checks prefixes
  in six catalogues. [Exhaustive controls](../src/builtin_identity_guard.rs)
  compare lookups with the former scan on every known ID, every proper
  prefix, case changes, unrelated user names and extended spellings.
  A prefix by itself never selects an operation.
* [#1124](https://github.com/wavect/semaprax/issues/1124) removes the
  [transport](../src/semantic_service_transport.rs) array clone and the
  second copy of each path and source string. The owned and borrowed
  [constructors](../src/project/incremental.rs) share the same checks.
  This saves input copies. The service still stages a fresh cache,
  authenticates the expected revision and computes a complete successor
  before adoption.

## Paired edit costs

For [#1125](https://github.com/wavect/semaprax/issues/1125) the
[paired driver](../benchmarks/cross-language-v1/rattle/paired_refresh.py)
opened two persistent SEMAPRAX processes per Project size. The baseline
formatted one temporary Project for both processes. Each received the same
malformed edit (`SPX-P201`), a successful warmup against the original
revision and 30 distinct shared helper edits. Successive pairs alternate
which process goes first. Only one request runs at a time. Every two
edits the helper switches operand order, so each order of execution sees
both expression shapes. The opening, refusal and warmup are excluded
from the latency distribution.

| Callers | Previous median | New median | Reduction | Previous p95 | New p95 | New within 100 ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 14.670 ms | 12.985 ms | 11.5% | 15.341 ms | 13.400 ms | 30/30 |
| 100 | 527.920 ms | 439.268 ms | 16.8% | 533.687 ms | 461.553 ms | 0/30 |

The candidate finished sooner in all 60 measured pairs. All 66 pairs
including the controls returned identical bytes through the final LF.
The driver checks that each accepted edit adopts a distinct revision,
that the old revision remains usable after refusal, and that the Project
files and compiler binaries stay unchanged. The [local record](../benchmarks/cross-language-v1/rattle/local-paired-refresh.json)
retains response hashes, workspace revisions, source hashes and individual
microsecond observations. Offline checks can recount the results. Only
the live driver compares both full replies.

These are two local 0.11.0 development binaries on Darwin 25.5.0 arm64
with Python 3.14.2. The baseline was retained from the previous review
and copied before these edits. The candidate includes all three changes
together. The record identifies the binaries by SHA-256 because the
version strings do not encode Git revisions. The experiment cannot
assign a separate speedup to each change, predict release or multi-host
performance, or establish a lead in execution time, token use or proof
coverage over Rattle.

The 100-caller case still missed 100 ms on **every** run. The share of
refresh stacks inside entry linking fell from 29.8% to 16.4%. Cleanup
context validation still appeared in 59.6% of candidate refresh stacks.
The next experiment should count validation passes per unchanged function
and measure the cost of each pass before attempting to reuse any result.
Any reuse across revisions would need independent evidence that the
relevant declarations, types and cleanup plans are unchanged.

## Focused replay and coverage

Set `OLD_SPX` and `SPX` to distinct absolute executable paths built with
matching profiles. The following commands run the offline controls and
then print a new local record without overwriting the archived run.

```sh
cd benchmarks/cross-language-v1
python3 -B -m unittest rattle.tests.test_paired_refresh rattle.tests.test_service_io
python3 -I -B rattle/paired_refresh.py --baseline "$OLD_SPX" --candidate "$SPX"
```

Nine workspace integration tests passed, including rollback, cold
equivalence, generic replay, owned data and real stdio sessions. The
two binaries also agreed on status, stdout and stderr for 20 paired
`check --json` and `doc --json` invocations. These covered ordinary
scalar selection, missing export diagnostics, the generic public
scalar export refusal, and the calculator, language command, line
command, HTTP, HTTPS and owned JSON examples. Eleven Python tests
passed.

The memory guard stopped the library test build when macOS reported
warning pressure. Five catalogue and input tests passed separately in
a small Rust harness using the same definitions. The in-crate library
tests, including the direct comparison of both private linker paths,
were unverified at this revision. No full gate ran.

The [subsequent Linux replay](OPT-FOLLOW-THROUGH.md#verification-boundary)
caught a one-module fixture error, then ran the corrected private linker
comparison in isolation. It preserved the one-module refusal as an assertion.
