# Workspace feedback and editor reliability

Status: Comparative review.

Audience: compiler and agent tooling contributors.

20 December 2026 · [Previous review](RATTLE-SEVENTEENTH-REVIEW.md) · [Experiment guide](../benchmarks/cross-language-v1/rattle/README.md#workspace-response-measurement-1120)

A 3,159-byte reply took 741 µs to extract with the old Python client and
2 µs with the updated reader. The complete retained calculator refresh
still took about 56 ms. The two measurements answer different questions.
Optimizing the reader removes a measurement cost. Reaching interactive
latency on larger Projects will require work inside the compiler.

## What upstream changes taught us

Rattle main remained at [3237c149](https://github.com/anthropics/rattle/commit/3237c1496bb7566637d2bacf51c67d8c984d4e56).
This pass screened 100 open issues and 100 open PRs, oldest first, and
read the patches for #104, #141, #171, #198 and #210. The patches are
proposals. Their fixes and performance claims are separate from main.

| Upstream finding | Decision and evidence on this branch |
| --- | --- |
| [PR #104](https://github.com/anthropics/rattle/pull/104) caps a header line and rejects a second content length. | The SEMAPRAX protocols use LF framing. A byte ceiling alone cannot resolve conflicting fields or a sender that stops mid-line. Check duplicates before ordinary JSON decoding, bind replies to pending requests, keep a fixed deadline and preserve the next frame when reads coalesce. |
| [Issue #136](https://github.com/anthropics/rattle/issues/136) and [PR #141](https://github.com/anthropics/rattle/pull/141) trace a Python worker stall to a large queue of tasks. | The local timer had a different stall. It wrote all input before arming the timer. A process could also exit while its child held the pipes open. Test both with finite stand-ins. |
| [PR #171](https://github.com/anthropics/rattle/pull/171) collects every case exit status. | A successful process can run the wrong set of cases. Three tests added in review 17 were missing from the manual job's exact inventory. Restore the entries and check real archived bytes even where tokenizer downloads are unavailable. |
| [Issue #142](https://github.com/anthropics/rattle/issues/142) and [PR #198](https://github.com/anthropics/rattle/pull/198) cover a 10% boundary missed by floating-point multiplication. | Use rational medians and deviations for integer microsecond budgets. Check 29 and 30 known observations and a large-integer case. |
| [Issue #159](https://github.com/anthropics/rattle/issues/159) describes an empty warmup set. [Issue #112](https://github.com/anthropics/rattle/issues/112) describes sensitive rankings across input paths. | Retain warmup data separately. Alternate order for the same bytes and for the same edit. Report framing, opening the Project and checking the edit separately. A warm label by itself proves no cache state. |
| [Issues #89](https://github.com/anthropics/rattle/issues/89) and [#150](https://github.com/anthropics/rattle/issues/150) discuss overlooked inputs and derived paths. [PR #210](https://github.com/anthropics/rattle/pull/210) checks both interface and record destinations. | The benchmarks use in-memory edits and temporary synthetic Projects. The reader writes no Project output. The [earlier writer review](RATTLE-SIXTH-REVIEW.md) covered a narrower native path. These experiments establish no general safety property for other artifact writers. |

## Frame extraction on identical bytes

[The driver](../benchmarks/cross-language-v1/rattle/frame_cost.py) opens
the calculator and captures a successful open, a malformed edit and a
valid edit based on the unchanged revision. For each validated response
it prefills two pipes with the same bytes, one per reader, outside the
timer. The previous reader uses readiness followed by unbuffered
`readline`. The new reader searches each newly read block once and
keeps any bytes following LF for the next reply. Each read must reproduce
the captured bytes. There is one excluded warmup pair and 30 alternating
measured pairs per frame. The clock stops before JSON decoding.

| Frame | Bytes | Previous p50 / p95 µs | Chunked p50 / p95 µs |
| --- | ---: | ---: | ---: |
| Open | 2,520 | 594.625 / 605.250 | 1.916 / 2.625 |
| Parse refusal | 435 | 103.000 / 108.333 | 1.667 / 2.042 |
| Shared helper | 3,159 | 741.417 / 746.625 | 1.959 / 2.250 |

[All 90 pairs](../benchmarks/cross-language-v1/rattle/local-frame-cost.json)
favored the chunked reader on this host. A prefilled pipe excludes
producer scheduling, work in the service, request delivery and validation.
A delayed writer can dominate either reader. This result applies to
the Python measurement client only.

## Whole requests

The [checked refresh run](../benchmarks/cross-language-v1/rattle/local-refresh-checked.json)
used a local macOS arm64 debug compiler identified by binary digest.
The retained process starts once. Each fresh process starts from the
original Project. One warmup and 30 measured pairs modify the same helper.
Every pair matched on Project revision, workspace revision and image
digest. The retained operation was faster in 28 of 30 pairs excluding
setup. Both routes met 100 ms on all 30 requests once open.

| Calculator operation | p50 ms | p95 ms |
| --- | ---: | ---: |
| Fresh session setup | 446.505 | 455.011 |
| Fresh refresh after setup | 57.521 | 58.707 |
| Fresh setup plus refresh | 503.938 | 514.737 |
| Retained refresh | 55.683 | 57.902 |

The client now includes decoding and identity checks in the total.
Comparing these numbers to earlier snapshots would mix changes in
measurement boundaries, compiler builds and host load. The local
[edit smoke run](../benchmarks/cross-language-v1/rattle/local-edit-smoke.json)
also compared six edit types on one-caller, calculator and 100-caller
Projects. A pipelined invalid edit left the base usable for a valid edit
in each Project. One retained shared edit on the 100-caller Project took
515.715 ms. That single observation warrants profiling. It cannot support
a p95 or a claim about scaling. Measure admission, invalidation and
receipt generation separately before changing cache reuse rules.

## What can be trusted

* [#1116](https://github.com/wavect/semaprax/issues/1116) covers the
  [manual workflow](../.github/workflows/opt-formatter.yml). Offline
  replay counts requests and bytes and verifies source and wire hashes
  across eight cases. The regular comparison still counts both tokenizers.
* [#1117](https://github.com/wavect/semaprax/issues/1117) and
  [#1121](https://github.com/wavect/semaprax/issues/1121) cover
  [hot reload](../editors/vscode/hot-reload.js). An activation must
  arrive in order, identify a watching session without uncertainty and
  match a known pending revision. Contradictory status, EOF or timeout
  leaves the state unknown. The last observed revision remains historical.
  A partial line cannot extend the 30-second request deadline. The
  controller never retries activation. The real local calculator probe
  exercised a refused edit and a successful entry-function replacement.
  These checks used Node and the compiler outside the VS Code UI.
* [#1118](https://github.com/wavect/semaprax/issues/1118) and
  [#1119](https://github.com/wavect/semaprax/issues/1119) cover
  [the external timer and scorer](../benchmarks/cross-language-v1/rattle/latency.py).
  The previous five-sample fixture exposed a warm p95 despite its
  insufficient status. A string could stand in for the required-law
  list and match one-character keys. The scorer now rejects malformed
  evidence. Timed-out or incomplete attempts stay in the denominator
  with no credited milestones. Two milestones with 30 observations each
  may have only one observation in common. A ranked warm stage needs 30
  complete pairs. These judgments have no publication authority.
* [#1120](https://github.com/wavect/semaprax/issues/1120) covers
  [the client](../benchmarks/cross-language-v1/rattle/service_io.py).
  Both request transmission and reply collection share a deadline.
  Identity and revision checks detect stale replies. The service remains
  responsible for semantic admission and receipt generation.

## Reproduction

Use the [three local measurement commands](../benchmarks/cross-language-v1/rattle/README.md#workspace-response-measurement-1120)
with an absolute compiler path. Run focused checks separately from the
repository root using Python 3.11+ and Node.

```sh
node --test editors/vscode/test/hot-reload.test.js
python3 -B scripts/test_verify_opt_checks.py
(cd benchmarks/cross-language-v1 && python3 -B -m unittest rattle.tests.test_latency rattle.tests.test_timed_process rattle.tests.test_latency_evidence rattle.tests.test_service_io)
(cd benchmarks/cross-language-v1/repair_context && python3 -B -m unittest test_diagnostic_cost)
(cd benchmarks/cross-language-v1/repair_context && python3 -B -S diagnostic_runs.py --semaprax "$SPX" --verify-bytes --compare diagnostic-run-cost.json)
```

No full gate or hosted workflow ran for this review. The observations
compare SEMAPRAX clients and session lifetimes on one host. They provide
no new Rattle execution, proof coverage or model token comparison.
