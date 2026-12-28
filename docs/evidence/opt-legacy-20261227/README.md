# Evidence for 20 inherited (OPT) issues

Status: Review of PR 3038 and its linked measurements.

Audience: Compiler developers reviewing performance evidence.

These issues use `(OPT)` in their titles. This 2026-12-27 review follows the
linked records through `9e046c278`. Each row identifies a useful next check.
Historical measurements apply to the revisions and fixtures in their receipts.
A focused pass alone does not close an issue.

## Final OPT decisions for PR 3038

The following seven proposals were retired as **not planned**. This includes
six of the original twenty issues and the separate compiler proof proposal.
The historical sections and logs describe the requirements at the time of each
measurement. Retiring a proposal leaves all language guarantees, test limits
and completion matrix entries in force.

| Issue | Decision and evidence | When to revisit |
| --- | --- | --- |
| [#606](https://github.com/wavect/semaprax/issues/606) | End the historical billing campaign. The [ShiftSim report](../../../benchmarks/event-sim-tokens-v1/reports/codex-current-source398b051e6-base398b051e6-20261009.md) records the original cohort. A new run cannot supply missing invoices for old attempts. Estimates remain separate from provider charges. | Start a new cohort with explicit spending approval, pinned tools, full acceptance cases and per-attempt receipts, including failures. |
| [#719](https://github.com/wavect/semaprax/issues/719) | Keep the [dedicated format operation](../../CHECKED-LITERAL-FORMAT-V1.md). In the [two private worker trials](#local-statements-and-format-workers-at-184cbbd8a) the same results took 62 and 85 steps versus 24 and 26. The replacement would change fuel exhaustion and allocation failure behavior. | Reconsider a replacement with matching fuel, failure and ownership semantics, independently reconstructed generated identities, graph and cache validation and backend evidence. |
| [#723](https://github.com/wavect/semaprax/issues/723) | Retain checked [record traversal](../../SCOPED-RECORD-VEC-TRAVERSAL-V2.md) and [key ordering](../../EXPLICIT-RECORD-SORT-KEYS-V1.md). The [application results](#local-application-results-at-58bf1e667) combine records, codecs and other changes. Retire the retrospective attribution experiment. | Isolate the representation change on identical applications with fresh matched attempts, including an independent workload. |
| [#724](https://github.com/wavect/semaprax/issues/724) | Keep bounded codec derivation. The [per-file inventory](#codec-source-inventory-for-723-and-724) shows why replacement files containing authored schemas cannot establish how many tokens an agent wrote. Retire the historical cost comparison. | Require trusted before-generation inputs, exact mixed outputs and matched trials that isolate codec use. |
| [#785](https://github.com/wavect/semaprax/issues/785) | Keep shared immutable declaration identities. The [16 checks and 18 preparation observations](#declaration-identity-remains-a-separate-measurement) cover identity semantics and allocation. Retire the separate live-agent comparison. Compiler memory use alone cannot establish agent efficiency. | Measure live tasks with matched compiler versions and an explicit hypothesis about agent behavior. |
| [#869](https://github.com/wavect/semaprax/issues/869) | Decline the proposed runner integration. A [retained receipt](../../HOST-COMPILER-RETAINED-RECEIPT-OBSERVATION-V1.md) cannot authenticate the effective sandbox or executable. [Execution admission](../../../benchmarks/compiler_execution_authority.py) remains disabled. The static plan test at `6471dc663` confirmed that a valid configuration cannot grant authority. | Require a runner that can bind the immutable executable, effective policy and environment, invocation and completion to one trusted observation. Never promote an agent-writable mailbox to authority. |
| [#2528](https://github.com/wavect/semaprax/issues/2528) | Retire the single all-target research ticket. The [proof coverage table](../../../proofs/kernel-stack/README.md#how-far-this-is-from-a-proved-compiler) records the open obligations. The [Wasm checks](../../../proofs/kernel-stack/print/test_print.py) apply to specific programs and models. General compiler correctness remains unproved. | Define a checkable theorem with a source fragment, target, failure and memory semantics, and explicit runtime assumptions. Keep the remaining targets visible in the coverage table. |

No new paid trials ran. These decisions establish no agent cost advantage,
trusted execution path, production helper replacement or general proof.

## Application authoring and measurement

| Issue | Established evidence | Missing evidence and next check |
| --- | --- | --- |
| [#606](https://github.com/wavect/semaprax/issues/606) Provider cost | [LogLens](../../../benchmarks/cli-tokens-v1/reports/codex-current398-20261009.md) and [ShiftSim](../../../benchmarks/event-sim-tokens-v1/reports/codex-current-source398b051e6-base398b051e6-20261009.md) each retained five attempts per arm. [TeamDesk round 9](../../../benchmarks/webapp-tokens-v2/reports/codex-round9-base9602c3-gateb4b13c6cb34b-source0e99277e3-20261009.md) needed corrected offline scoring. | Verify the pinned private TypeScript bootstrap before a fresh authorized 912-obligation TeamDesk campaign. Report billing only from trial receipts. Keep missing billing and fixed context null. |
| [#719](https://github.com/wavect/semaprax/issues/719) Checked literal formatting | [Dedicated HIR, grouped commit and comparisons](../../CHECKED-LITERAL-FORMAT-V1.md) cover LogLens 49/49 and ShiftSim 15/15 in both arms. Changed-file o200k counts fell by 393 and 8. | The ordinary private monomorphic helper, independent reconstruction, precharged expansion and full qualification remain outstanding. Recheck `checked_literal_format` in the language harness and `literal_format` in the library, including both sides of commit. |
| [#723](https://github.com/wavect/semaprax/issues/723) Typed record collections | [Borrowed traversal](../../SCOPED-RECORD-VEC-TRAVERSAL-V2.md), [stable key sorting](../../EXPLICIT-RECORD-SORT-KEYS-V1.md) and [v31 applications](../../APPLICATION-STARTER-V1.md) have focused evidence. | Compare the same typed application across interpreter, C11 O0/O2 and private strict Core Wasm, including ownership, allocation and profile refusals. Recheck Catalog23 and ShiftSim15 without positional packing. |
| [#724](https://github.com/wavect/semaprax/issues/724) Derived JSON codecs | [Orders](../../APPLICATION-JSON-NESTED-REQUEST-V1.md) exercised a 119,678-byte request across backends. [Response controls](../../APPLICATION-JSON-NESTED-RESPONSE-V2.md) cover 131,072 bytes and one over. | Start with `full_spelling_and_detached_decision_encode_on_all_backends`. Verify complete ShiftSim-shaped and independent request, decision and response paths, hostile profiles and every allocation refusal through cleanup. |
| [#732](https://github.com/wavect/semaprax/issues/732) Runtime failure localization | [Round 7 recount](../../../benchmarks/cli-tokens-v1/runtime_failure_localization.py) found one and two localization commands. Neither failed source nor input has a recorded digest. | Recover both exact pairs for compiler `60002439e` and replay. Measure avoidable turns separately on 49 cases before considering opt-in source-bound diagnostics. |

For #606, #723 and #724 retain every failure and timeout, alternate matched
arms with the same model, effort and requirements, and use strong idiomatic
TypeScript. Record turns, requests, raw and cached input, net proxy, authored
inventory proxy, elapsed times and estimated cost per acceptance separately.
For #723 and #724 first isolate each feature's archived source change, then
compare baseline and candidate with at least five fresh attempts per language
per condition on ShiftSim and an independent task. Require lower cost without
worse acceptance. Preserve [original schema and mixed output inventories](../../HOST-COMPILER-RETAINED-RECEIPT-OBSERVATION-V1.md)
separately. Paid trials require explicit authorization.

## Execution and publication

| Issue | Established evidence | Missing evidence and next check |
| --- | --- | --- |
| [#869](https://github.com/wavect/semaprax/issues/869) Compiler execution origin | [Local artifact validation](../../HOST-COMPILER-RETAINED-RECEIPT-OBSERVATION-V1.md) covered the original, resolved and mixed inventories. #3219 closed only the [canonical stdout bytes](../../JSON-CODEC-PUBLICATION-SEAL-V1.md) gap. | [Admission](../../../benchmarks/compiler_execution_authority.py) still refuses. Prove equal or narrower effective sandbox and environment, then bind one runner-owned invocation, immutable executable, cwd, arguments, status and seal to the no-follow snapshot. Refuse forged or replayed completions. |
| [#873](https://github.com/wavect/semaprax/issues/873) Release partitions | [105 ordered comparisons](../opt873-release-publication-20261113/README.md) reproduce the merged tree. On December 27 the raw-diff retries for checkpoints 72, 81, 121 and 131 returned HTTP 502, 502, 504 and 502 respectively. None delivered a diff. | Check raw delivery separately from blob and tree replay. Verify actual partition PR mergeability and preserve every consumer. Four original commit bindings remain unavailable for separate archive qualification. |

## Workspace and HIR

The [shipping builder](../../../src/workspace_graph.rs) defaults to 128 MiB.
Use an isolated 64 MiB image for the original application limits. The
[application traces](../opt903-loan-release-20261113/application-ownership/README.md)
show why a forecast pass can still end in `SPX-G171`. Catalog admitted its
forecast and later requested 40 bytes with eight left. The revised ShiftSim
source and Normalizer exceeded the same cap during forecasting. A first refused request gives
no total recovery estimate.

The [diagnostic driver](../../../scripts/measure_opt903.py) selects Catalog23,
ShiftSim15 and LogLens49 individually and checks the Normalizer manifest.
A recorded refusal completes the measurement only. Retain the separate
Normalizer 36+14 functional cases, 69,710-byte and 160M controls. Keep the
original compiler and fixture identities, forecasts, cumulative debits,
allocator requests, peaks and teardown separate.

### Recheck at 9e046c278

The [December 27 job](https://github.com/wavect/semaprax/actions/runs/52081558992/job/161039339608)
used Ubuntu 24.04 x86-64 and Rust 1.97.1. Its disposable checkout changed
only the ceiling, the fallback message and the matching assertion. The
workflow measured all four outcomes. Three owners still refused with
`SPX-G171`. No 128 MiB results enter this table.

| Owner | 64 MiB outcome |
| --- | --- |
| Catalog23 | The 18-module forecast of 64,798,730 bytes fit. Live HIR expression and type lowering requested 121 bytes with 88 remaining and no reserved floor. The 23 functional cases were not reached. |
| ShiftSim15 | Six retained forecasts totaled 59,528,435 bytes. Resolving `src/response.spx` added 13,109,553, exceeding the ceiling by 5,529,124 before the 15 cases. |
| Normalizer | Seven retained forecasts totaled 67,032,041 bytes. Adding 286,142 for `dependencies/std.io.lines/0.1.0/lines.spx` exceeded the ceiling by 209,319. This was a manifest check only. |
| LogLens49 | The selected-file test passed all original CLI49 assertions at native O0 and O2. |

These are separate workloads. Passing the first refusal point might expose a
later one. The changed first request in Catalog cannot quantify a saving across
platforms or revisions.

### Recheck at 9cc96ec1a

The [second December 27 run](https://github.com/wavect/semaprax/actions/runs/52093101918/job/161076267879)
used the same disposable 64 MiB ceiling and fallback, Rust 1.97.1 and Ubuntu
24.04 x86-64. The driver distinguishes a measured refusal from acceptance.
Three owners still refused with `SPX-G171`.

| Owner | First observed result |
| --- | --- |
| Catalog23 | The 18-module forecast fell by 6,290,723 to 58,508,007 bytes. Live retained loan sidecar acquisition requested 501,590 with 312,721 remaining and no reserved floor. The 23 cases did not run. |
| ShiftSim15 | The refusal moved past `src/response.spx`. Ten earlier modules retained 63,161,907 forecast bytes. Adding 4,829,280 for `dependencies/std.data.json.doc/0.1.0/doc.spx` exceeded the ceiling by 882,323 before the 15 cases. |
| Normalizer | Six earlier modules retained 66,297,482 forecast bytes. Adding 868,397 for `dependencies/std.data.ndjson/0.1.0/ndjson.spx` exceeded the ceiling by 57,015. The failing module changed. No functional cases ran. |
| LogLens49 | All original selected-file assertions passed at native O0 and O2. |

These observations include other changes since 9e046c278. Neither the first
shortfall nor a sum of forecast differences measures the cost of completing
an application. Both physical [descriptor controls](../../DESCRIPTOR-FORECAST-V1.md)
passed. Six related synthetic fixtures stopped at `SPX-P101` before their
assertions. Two source inverses failed length authentication (#3265).
A separate certified fallback test exhausted its test thread stack (#3232).
The library step failed.

The independent passing controls in that run measured the following.

* **Ordinary replay (#892).** At 64 rows the complete old and current
  receivers charged 21,284,561 and 21,212,781 bytes. The zero and one-row
  cases each cost 2,980 bytes more. The independent oracles used their own
  accounts. The callable-limit and primitive-codec controls passed, as did
  both native codec tests. See [earlier measurements](../../ORDINARY-REPLAY-RECEIVING-V1.md#focused-replay-and-application-results)
  for the shipping and original-limit distinction.
* **Shared prefixes (#899).** Both fixtures observed seven pairs, 119 rounds
  and seven tail or exhaustion turns. With shared identities, seven first
  heads and 105 subsequent observations were certified with 525 replay work
  calls. The complete debit fell from 90,788 to 74,338. Equal contents at
  distinct indices required seven first comparisons and 105 loaded
  comparisons. That debit rose from 90,788 to 95,079. Neither fixture
  estimates the frequency of shared identities in an application.
* **Empty name filters (#3238).** For 2,176 calls the cached forecast
  fell from 13,142,242 to 12,676,578. Full and retained estimates fell
  from 16,895,096 and 16,896,383 to 16,290,168 and 16,291,455. The
  zero-call control was unchanged. Each estimate for the one-call control
  with a binding rose by 18 bytes. These three estimates are alternatives.

## Projection and application controls

| Issue | Established evidence | Missing evidence and next check |
| --- | --- | --- |
| [#764](https://github.com/wavect/semaprax/issues/764) Scalar cleanup absence | [Cached constructor pricing](../../../src/workspace_graph/expected_projection/cached_exact.rs) removes proven absent root storage. | Run `cached_exact::tests::` cold and cached on identical sources. Check owned descendants, lazy failures, fallback, live charges and original-limit applications. |
| [#765](https://github.com/wavect/semaprax/issues/765) Private authority | [Borrowed authority](../../PRIVATE-NOMINAL-LAYOUT-CLOSURE-V1.md) retains the prior map differential. | Run `authority::view_tests::` and the [scratch and invocation selectors](../private-authority-roots-scratch-765-20261016/pending-selectors.json). Check imported providers, cache, aliases and class fallback through Drop. |
| [#785](https://github.com/wavect/semaprax/issues/785) Declaration identity | [18 paired preparations](../opt785-application-preparation-20261113/README.md) reduced requested and peak bytes with unchanged first refusals. | Audit the [legacy constructor](../../DECLARATION-IDENTITY-BACKING-V1.md) for missing charges. Recheck graph/cache parity and successful application receivers before live trials. |
| [#903](https://github.com/wavect/semaprax/issues/903) Transient loan scratch | [December controls](../opt903-loan-release-20261113/README.md) include later concurrent scratch in the four-module forecast. The 474-byte dense probe peaked at 425,714 against 553,732 forecast. | Repeat `uncached_peak::retained_scratch_tests::`, the original dense probe and application checks. Preserve uncovered fallbacks and charge later scratch exactly once. |
| [#904](https://github.com/wavect/semaprax/issues/904) Validation frames | [17 scoped controls](../opt903-loan-release-20261113/opt904-scoped/README.md) passed on Rust 1.98.0 using separate reference financing. The 392-byte calls64 fixture is distinct from #903. | Reproduce both frozen Rust 1.97.1 arms at original budgets. Require 66/66 records each with sizes, alignment, diagnostics, all charges and Drop. |
| [#946](https://github.com/wavect/semaprax/issues/946) Sparse call facts | [Sparse prototype](../expression-fact-arena/opt946/README.md) raised all six child debits and whole ordinary charges from 512,778 to 526,354 despite lower peak. | Keep inline storage. Compare a different funded design through complete allocation and Drop, including duplicate non-calls, Selected and alternating leases, before adoption. |

## Cleanup plan replay

Use the [paired cursor rules](../../ORDINARY-LEXICAL-PLAN-CURSOR-V1.md) and
[historical measurements](../opt903-loan-release-20261113/README.md).
For every comparison keep the immediate predecessor, exact work order,
six diagnostic fields, exact and short budgets, sticky failures and complete
allocation and Drop counts. Separate shipping calls from test-only comparisons.
Retain cold losses. Composed savings cannot be added to predecessor savings.

| Issue | Established evidence | Missing evidence and next check |
| --- | --- | --- |
| [#886](https://github.com/wavect/semaprax/issues/886) Pair-local path views | The 115-pair, 266-round fixture saved 30,816 reservation bytes. One cold pair cost more. Both external arms refused application preparation. | Use `pair_scope_tests::` and count actual prepared pairs and rounds on completed production codec calls. Keep the unopted test crosscheck intact and report it separately. |
| [#888](https://github.com/wavect/semaprax/issues/888) Fused paired consumption | [Paired traversal](../../../src/cleanup_plan/replay/ordinary_plan_history/comparison_owner/paired_value.rs) has immediate #886 controls. | Compare shipping calls before and after fusion, including five extra banks, tails, exhaustion, swaps and right failure after left advancement. Recheck native codecs and full ShiftSim and LogLens commands. |
| [#889](https://github.com/wavect/semaprax/issues/889) Inline singleton exits | [Borrowed labels](../../../src/cleanup_plan/replay/factored/canonical_shared/inline_singleton.rs) kept 40-byte frames and saved 814 bytes on a 64-chain with cold and many-label losses. | The [four added controls](https://github.com/wavect/semaprax/actions/runs/52088968295/job/161062947250) passed at 8567b7070, including grouped targets and capacity crossings. See [rerun limits](../../LEXICAL-CANONICAL-SUCCESSORS-V1.md#historical-scope). |
| [#892](https://github.com/wavect/semaprax/issues/892) Retained receivers | [Composed receiver](../../ORDINARY-REPLAY-RECEIVING-V1.md) saved 71,780 bytes on 64 rows and cost 2,980 more cold. The [flat tail](../opt892-neutral-sequence-20261211/successor.md) regressed. | The [December 27 recheck](#recheck-at-9cc96ec1a) repeated the receiver saving and the cold loss. Application recovery remains open under #903. |
| [#898](https://github.com/wavect/semaprax/issues/898) Absent call carriers | [Pricing](../../../src/workspace_graph/expected_projection/cost.rs) deducts six carriers for proven ordinary roots. Some dense cases still cost more. | Run `complete_pre898_forecast_comparison_discloses_every_cold_and_dense_row`. Match independent root census to all old charges, current live windows and original-cap application outcomes. |
| [#899](https://github.com/wavect/semaprax/issues/899) Shared prefixes | [Profiling capture](../../WORKFLOW-PROFILING-V1.md) reports seven hits, 105 certified observations, 525 work calls and zero captures. | Count actual shared segments in reached application calls, retaining foreign-owner, fallback and unwind controls. Synthetic prefix counts cannot establish application savings. |
| [#902](https://github.com/wavect/semaprax/issues/902) Certified first heads | [Composed comparison](../../ORDINARY-LEXICAL-PLAN-CURSOR-V1.md) found 17 cheaper and 63 dearer rows. Whole32 reached zero paired calls. | Measure acquired and completed certificates on reached production calls. Preserve mixed work/byte precedence, fallback and cold banks. Keep #900 and #902 attribution separate. |

## Two more historical HIR fixtures (#3234)

The [December 27 job](https://github.com/wavect/semaprax/actions/runs/52086352211/job/161054603370)
at `34f9c3f2c` built each pinned image in turn. Its
[diagnostic runner](../../../scripts/opt904-matched-observation.py) moved
only the `calls64` fixture to the end of each observer in the disposable
worktrees. The [receipt](calls-last.json) records both executable and log
hashes, successful full-call observations, and each case's charges,
diagnostics and first refusal. The rows follow the runner's
`diagnostic_sources()` order. The original patches remain unchanged.

Both images emitted 60 records across ten sources. The complete accepted
graphs and the full, exact and hostile six-field diagnostics matched across
images. Each image also reproduced its own one-short, zero and reserved-floor
refusals. These two previously unreachable full calls cost more in the later
image, even though its observed frame was 144 bytes versus 224, both aligned
to eight bytes.

| Fixture | Earlier debit | Later debit | Earlier requested and freed | Later requested and freed |
| --- | ---: | ---: | ---: | ---: |
| `variant_witness` | 401,895 | 826,523 | 163,962 | 297,762 |
| `generic_guard` | 1,606,696 | 3,617,998 | 528,251 | 559,267 |

Both test executables exited 101. At the original 64 MiB ceiling the
earlier `calls64` run requested 48 bytes with 22 remaining. The later
one requested 2,536 with 171 remaining. Both returned `SPX-H006`. Neither
image qualifies the original 66-record comparison. The observations span
different revisions and cannot isolate a saving from #904. The
[later scoped replay](../opt903-loan-release-20261113/opt904-scoped/README.md)
uses a different executable and keeps the reference comparisons on a
separate account.

### Missing frame requests in the earlier image (#3259)

All ten earlier full calls in [the retained receipt](calls-last.json)
report a 224-byte frame, an empty request list and zero frame backing.
The [original validator](https://github.com/wavect/semaprax/blob/8446e3a1794ede157a336cbe1969cfab3aac30ab/src/hir/validation.rs#L2211-L2216)
pushes an entry frame into empty storage, which
[requires a positive capacity](https://github.com/wavect/semaprax/blob/8446e3a1794ede157a336cbe1969cfab3aac30ab/src/hir/validation/scope_checkpoint/storage.rs#L69-L80).
These traces leave the earlier backing cost unknown. The frame sizes and
later requests cannot establish a saving.

Qualification now requires each image's full and exact runs to report the
same nonempty sequence of positive requests and acquisitions for each
fixture. Only the diagnostic calls-last reader accepts the earlier image's
empty sequences. Both original 64 MiB calls64 refusals still stand. The
[offline regressions](../../../scripts/tests/test_opt904_matched_observation.py)
exercise the reader without changing either frozen probe or qualifying a run.

## Borrowed parameter reads in the final forecast (#3262)

Mode six keeps one name inline for the first parameter declared as
`borrow str` or `borrow Slice<u8>` in an authenticated nongeneric function.
Each direct read retains its expression and binding identities. Neither
view has a nominal type identity, so each read removes one slot worth
16 times the module's maximum reachable identity length. This applies
independently to the full and retained estimates. The loan plan, cleanup,
live charges, local initializer proofs and call classifications are unchanged.

The [reader](../../../src/workspace_graph/expected_projection/mode6_identity/mod.rs)
keeps the previous estimate for a duplicate or shadowed name, a function
with closures, an incomplete scope walk or a different source owner.
The [focused controls](../../../src/workspace_graph/expected_projection/mode6_identity/view_tests.rs)
compare both import choices with the original identity census and exercise
HIR, cleanup and scratch accounting. The historical Normalizer refusal
above predates this change. A smaller forecast alone cannot establish
admission under the original 64 MiB ceiling.

## Direct view calls in the final forecast (#3274)

The raw [identity census](../../../src/workspace_graph/expected_projection/identity_slots.rs)
reserves four slots at an ordinary call plus the slots for each operand.
A direct call to `array_as_slice`, `bytes_as_slice`, `string_as_str` or
`str_as_bytes` on a named root produces a borrowed place. The call keeps
its expression ID, compiler operation and root binding. Its result has
no nominal type ID. Mode six can therefore omit one slot at this call in
both estimates. A direct read of a borrowed parameter can separately
qualify under #3262 at the operand. No other operand cost changes.

The [walk](../../../src/workspace_graph/expected_projection/mode6_identity/locals.rs)
uses the first parameter if unambiguous or a unique local after its
initializer and within its declaring block. Tracking scope separately
from scalar classification fits the existing paid row. View results do
not establish scalar facts. The proof checks the module and function
against the current source, rejects collisions with declarations, aliases,
native imports and local names, and excludes generic functions and closures.
An incomplete scope walk supplies no reduction. Calls with a projected
or computed argument keep all four slots. Invalid argument types must
still fail resolution. The formula leaves the live ledger, cleanup,
loan validation and all earlier estimates unchanged.

The [controls](../../../src/workspace_graph/expected_projection/mode6_identity/view_call_tests.rs)
compare the resolved operations and both forecasts with independent
references. A difference in forecasts cannot establish application
admission, total allocation cost or elapsed time.

## Authenticated comparisons at 3642d593e (#3268, #899, #902)

The [64 MiB job](https://github.com/wavect/semaprax/actions/runs/52098641554/job/161094112391)
finished both application probes before the runner shut down during
the separate library build. The [retained rows](plan-3642d593e.txt)
contain the fixture digests, all 59 event counts and admitted byte totals
per manifest, the original refusal, three native summaries and 48 native
file digests. Both probes used the instrumented production algorithm.

| Checked manifest | Completed owners | Prepared pairs | Rounds | Identity hits | Replayed observations | Replayed work | Physical borrowed right steps / tails |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Catalog | 55 | 9,843 | 25,435 | 8,583 | 7,009 | 35,045 | 3,238 / 471 |
| ShiftSim | 143 | 23,341 | 57,591 | 19,510 | 14,740 | 73,700 | 7,621 / 1,113 |
| Normalizer | 0 | 0 | 0 | 0 | 0 | 0 | 0 / 0 |

All aggregate counts were complete. Individual detail was incomplete
for ShiftSim. The first two rows cover checked-in manifests only.
Their generated Catalog23 and ShiftSim15 variants remain separate.
The third refused before reaching comparison. After #3262, the unchanged
Normalizer passed the previous forecast boundary at `ndjson.spx`.
Eight earlier modules retained 67,007,493 bytes. The 385,360-byte
`limits.spx` forecast exceeded the limit by 283,989 bytes.

Both external native codec tests passed. Each of the valid, byte-limit
and item-limit profiles finished 744 owners and reported 110,493 pairs,
312,405 rounds, 207,302 empty segments, 35,670 tails and no exhaustion
or terminal comparison. The native counts were complete and detail
was truncated. These totals describe activity at this revision.
They cannot isolate an earlier optimization or establish a runtime gain.

## Nested scalar results in the final estimate (#3281)

In the Normalizer dependency
[`number_end`](../../../std/data-json-doc/src/doc.spx#L55-L63), the first
conditional returns either `start + 1usize` or `start`. The syntax-only
rule knows the first result is scalar. The
[declaration-order walk](../../../src/workspace_graph/expected_projection/mode6_identity/locals.rs)
can also prove the second result from the unshadowed parameter. It can
then classify the conditional and later reads of its result.

The walk distinguishes a result already proved by syntax, one needing
local evidence, and an unknown result. A nested block inherits its tail.
An `if` needs both branches. A `match` keeps the syntax-only rule.
Only the second kind of proof can remove two more slots for a block
or conditional, one nominal result and one owned temporary. The expression
identity, operands, earlier effects and enclosing function or contract
root keep their charges. An inferred local keeps a separate flag in the
existing paid row. Classification ends with its declaring block.

The extension requires the exact source program and function. It excludes
generic functions, closures, ambiguous names, imported aliases and borrowed
views. An incomplete traversal discards the extension. The
[focused comparisons](../../../src/workspace_graph/expected_projection/mode6_identity/locals/result_tests.rs)
cover both import choices, owned and borrowed resolution, invalid source,
full and retained forecasts, and exact, short and reserved-floor budgets.
A change to the forecast alone cannot demonstrate application admission.

## Recheck at 034b9843d

The [64 MiB job](https://github.com/wavect/semaprax/actions/runs/52100363107/job/161099623079)
passed 29 of 34 individually selected library checks. The unchanged
Normalizer retained 66,871,957 bytes across eight modules, 135,536
fewer than at 3642d593e. The 385,360-byte `limits.spx` forecast still
exceeded the 67,108,864-byte ceiling by 148,453. The #3281 changes
postdate this measurement.

* All 14 private authority and scratch controls passed, including
  stale, duplicate, foreign and unwind paths. The #765 requirement for
  actual application admission remains open.
* Six descriptor controls and three borrowed-parameter read controls
  passed. The direct-view suite passed the exclusion and scratch cases.
  Its paired comparison incorrectly requested the retained phase first.
  The paired owner rejects this order before inspecting the source.
* The opt-in right fallback counter passed with a 16 MiB test thread stack.
  The complete 558-source replay passed. Two other source checks failed.
  The 64 MiB overlay shortened `diagnostics.rs` from 23,937 to 23,935
  bytes, so physical source validation needs the shipping checkout.
  Separately, a repeated JSON key hid the 78,919-byte current graph
  specification behind a 78,550-byte predecessor. Each now has a distinct
  stage with its own length and digest.
* The other two failed fixtures used an unsupported NUL escape and
  compared a whole-module report including three automatic ID warnings
  against an expression-only oracle. Both need new execution evidence.

### Fresh endpoint storage (#3269)

The [storage control](../../../src/workspace_graph/loan_retention/scratch_tests.rs)
preserved point identity, ordered segments, duplicates and total payload.
The header was 80 bytes with four boxes and 40 with one box plus four
lengths. The following requested totals also equaled the measured peaks.
Both sides released all bytes without reallocation.

| Input | Rows | Payload bytes | Current bytes / allocations | Packed bytes / allocations |
| --- | ---: | ---: | ---: | ---: |
| Resolved | 20 | 112 | 1,712 / 31 | 912 / 15 |
| Empty | 1 | 0 | 80 / 1 | 40 / 1 |
| Duplicate | 2 | 14 | 174 / 4 | 94 / 2 |
| Width limit | 1 | 131,084 | 131,164 / 5 | 131,124 / 2 |

Even without conversion overhead, the 188,869-byte shortfall at 9cc96ec1a
would require 4,722 such rows. A single function permits 4,096. A retained
group can hold multiple plans. Its actual mix and any additional costs
need separate measurement. The test changes no runtime storage or charge.

### Catalog retention at 9cc96ec1a (#3270)

The [64 MiB job](https://github.com/wavect/semaprax/actions/runs/52102514000/job/161106557400)
recorded [one authored group](catalog-sidecars.json) at the first refusal.
Of 15 selected functions in `catalog.request_schema`, six held nonempty
plans with 22 loans, 4,534 endpoints and 4,812 edges. The group requested
501,590 bytes with 312,721 available. Earlier groups, fallback and separate
identity storage contributed zero.

At this count the endpoint header change alone would save 181,360 bytes,
leaving a 7,509-byte deficit. Pooling endpoint and edge IDs could save
275,280 before conversion costs, leaving 86,411 bytes for other work.
These estimates do not change the live charge or qualify any of the 23
cases in #903.

### Initial loan endpoint charges (#3298)

The [funded materializer](../../../src/loan_plan/paid_materialize.rs)
specializes the union of **incoming or outgoing contributions**. Two equal
IDs on different edges still take the full union path. On a 64-bit target
an empty direction removes a 24-byte vector charge. One contributed ID
removes 40 bytes, including 16 bytes of actual slice-heap backing. The
fallible final buffer is still paid and converted at exact capacity.
The new selector costs 12 bytes for **every** direction, plus one
`EndpointCold` charge per plan reaching this stage. Small and dense plans
can lose. Narrow layouts keep the previous path when the selector costs
as much as an empty vector.

Run `cargo test --locked -p semaprax --lib direct_endpoint_rows_ -- --nocapture --test-threads=1`
to compare complete attachments and isolated directions against the
previous receiver. Positive net means fewer bytes debited. The allocation
counts cover requested backing through drop. The historical 9,068
directions and 5,621 output IDs imply at least 3,447 empty directions,
or 82,728 gross bytes on that layout. Those counts cannot determine the
number of singleton contributions. They give no current net result or
change to the original Catalog23 refusal.

### Format staging baseline (#3282)

The [standalone](format/fields.spx.txt) and [aggregate](format/aggregate.spx.txt)
sources exercise zero, five and 32 fields, a mutable scalar read before
mutation, owned strings, UTF-8 and an embedded NUL. The local d6db67f76
debug compiler (SHA-256 `474f4d452a69585979c98b7a4edbe1b6efd361f0bf02f5c5210d49bf89dbc44a`)
emitted 16,738 and 20,852 bytes respectively. The
[focused workflow](../../../.github/workflows/opt-controls.yml) pins both
input and output digests and the exact invocations. Equality covers the
two Wasm files only. The allocation probe isolates constructing and
releasing the field buffers, outside runtime execution.

### Earlier frame registration and rejected graph (#3278, #3286)

The [registered observer run](https://github.com/wavect/semaprax/actions/runs/52103333346/job/161109163003)
compiled the pinned earlier image at 8446e3a17. The test binary had SHA-256
`3fa0b41af37c7253a05298526a67842718983a2509bc8d0ab0ba66e0a09b2c92`.
It passed the two inverse controls and exited 101 on the final
`calls64` fixture (48 requested, 22 remaining). The workflow failed
again in the reader. The historical `borrowed` graph contains duplicate
`ownership_mode` fields in two match objects. Each has a result mode of
`value` followed by a match mode of `borrow` or `own`. The current
[graph controls](../../../src/graph/tests.rs) distinguish these roles (#2772).
The original graph equality observations above mean byte equality only.

The [complete log](registered-frame.log.gz) preserves the failing run.
[Offline replay](../../../scripts/opt904-matched-observation/REGISTERED-OLD.md)
checks the registered earlier observer against the original graph digests
and outcomes. The frame reader requires the exact historical rejection
and publishes no graph. The original qualification reader still rejects it.

| Fixture | Earlier backing at 224 bytes | Later backing at 144 bytes |
| --- | ---: | ---: |
| deep_binary | 110,656 | 71,136 |
| tiny | 1,792 | 1,152 |
| witness | 9,856 | 3,168 |
| guarded | 4,928 | 3,168 |
| never | 4,928 | 3,168 |
| mixed | 4,928 | 3,168 |
| borrowed | 13,440 | 7,488 |
| nested | 53,760 | 34,560 |
| variant_witness | 4,928 | 3,168 |
| generic_guard | 10,304 | 6,624 |

Both alignments were eight. The later column comes from the earlier
[calls-last run](calls-last.json). Ordered capacities differed between
revisions for `witness` and `borrowed`. These are capacity charges only.
Neither executable qualified all 66 records. The table cannot isolate a
net change in whole-caller cost.

## Shipping checks at 49828fe2a

The [unmodified run](https://github.com/wavect/semaprax/actions/runs/52104327575/job/161112383511)
passed three Wasm cases, three Project cases, catalog regeneration and
30 of 31 selected library tests. The five earlier failures at 034b9843d
passed. Regeneration changed the agent bundle's package and diagnostic
catalog identities and its envelope digest. [50df1d1e6](https://github.com/wavect/semaprax/commit/50df1d1e644b2ae347fd716b7dcbec146733aa85)
records that bundle.

The four #3281 witnesses passed. For the Normalizer dependency
`doc.spx`, both the full and retained estimates fell by 73,920 bytes.
Those are alternative estimates for the same module. This run did not
exercise the complete application at 64 MiB.

The #898 accounting identity passed for repeated statement calls with 64
headers, 128 groups and 2,048 qualifying argument calls. Its mode 5
comparison then failed. The proof cost 2,974,004 bytes and avoided
2,048 × 1,360 bytes. The result was 13,220,540 bytes against 13,031,816
before the proof, a 188,724-byte loss. The failure stopped that test
before the remaining rows. [#3291](https://github.com/wavect/semaprax/issues/3291)
retains the original comparisons and reuses a borrowed raw header within
a single lookup. Only its position can survive that query.

### Literal formatting costs

Both Wasm artifacts matched the d6db67f76 files byte for byte. The
#3282 staging probe observed the following requested bytes and peak
live bytes. Every allocation was released.

| Fields | Earlier total / peak | Current total / peak | Earlier allocations / reallocations | Current allocations / reallocations |
| ---: | ---: | ---: | ---: | ---: |
| 0 | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 |
| 5 | 116 / 96 | 40 / 40 | 3 / 1 | 1 / 0 |
| 32 | 608 / 384 | 256 / 256 | 5 / 3 | 1 / 0 |

The separate #3272 private wire control required 187 and 188 bytes for
zero fields, 1,327 and 1,333 for five, and 7,506 and 7,539 for 32.
All six measured totals matched the initial charge and were released.
That check does not establish ordinary HIR support for #719.

For #3289 the same d6db67f76 compiler and the identical standalone source
produced a 49,228-byte native translation unit. Its SHA-256 is
`b310ebb3e9cd4ae547b422d21e342bd551733d9fb2295a87e0d5bd1ac69db5e1`.
The native control captures the C file supplied to Clang before execution.

### External codec comparison for #886

The [serial Linux comparison](https://github.com/wavect/semaprax/actions/runs/52106976863/job/161120925168)
used the [runner at 50df1d1e6](https://github.com/wavect/semaprax/blob/50df1d1e6/scripts/opt886_pair.py)
and two independently built native harnesses. The [result](pair886/result.json)
records the corrected overlay, original blob identities, toolchain,
commands, binary hashes and exact diagnostics. The four compressed case
logs reproduce the SHA-256 values after decompression.

Both cases stopped at initial preparation in both revisions. The manifest,
application, schema and tests matched in each pair, giving eight shared
checkpoints of 48. Both reported `SPX-G171` at HIR final validation under
the original 67,108,864-byte limit with a zero reserved floor.

| Revision | Requested at first refusal | Remaining |
| --- | ---: | ---: |
| 4624d6b6a | 258 | 112 |
| 3f3f211de | 304 | 193 |

The two first refusals may occur at different operations. Subtracting their
remaining balances would not measure savings. Neither arm reached the
final generated sources or native allocation assertions. The instrumented
counts at 3642d593e remain separate.

### Historical decoder precondition for #888

The [first attempt](https://github.com/wavect/semaprax/actions/runs/52108374595/job/161125402783)
stopped compiling 6d08c02f8 with [E0026](pair888/initial-build.txt).
No case ran. The historical AST and decoder have identical Git blobs
on 6d08c02f8 and cdb282bcb. Only a method call carries type arguments.
The decoder tried to inspect that field on a super call as well.

The [fixture installer](../../../scripts/opt886_fixture.py) checks both
original blobs and the syntax tree traversal before it edits either
disposable checkout. It preserves the method type scan and the shared
walk of super-call argument expressions. The corrected decoder SHA-256
is `5007d23027e20e8cc50737bee8db72b03a9665379f815f7e4532453b1b28cf77`.
It applies only to the #888 pair. Any resulting comparison describes
corrected sources. The shipping decoder and the #886 pair are unchanged.

The [corrected run](https://github.com/wavect/semaprax/actions/runs/52111557015/job/161135531563)
compiled both inputs. The [receipt](pair888/result.json) records the source
and decoder hashes, commands and complete diagnostics. Each of the four
case logs beside it decompresses to the recorded SHA-256. Eight of the 48
checkpoints matched. All four cases stopped during initial preparation
under 67,108,864 bytes, at HIR final validation with `SPX-G171`.

| Corrected revision | Requested at first refusal | Remaining |
| --- | ---: | ---: |
| 6d08c02f8 | 1,210 | 926 |
| cdb282bcb | 289 | 256 |

This resolves the decoder compilation problem. Neither revision reached
the native allocation assertions. The refusing operations may differ, so
these balances cannot establish a fusion gain or qualify #888.

### Recheck at 4eddc3f2d

The [December 27 original-cap job](https://github.com/wavect/semaprax/actions/runs/52109215335/job/161128052243)
repeated the same four owners. Its success means that all four
outcomes were classified. Only LogLens49 passed. The other three
returned `SPX-G171` before their functional checks.

| Owner | Observed 64 MiB boundary |
| --- | --- |
| Catalog23 | The 18-module forecast fit at 57,976,887 bytes. Live loan candidate inventory requested 96 bytes with 44 left and zero floor. This is the first refused request. |
| ShiftSim15 | Ten earlier modules retained 62,793,459 forecast bytes. Adding 4,733,760 for `doc.spx` exceeded the limit by 418,355. The comparable step at 9cc96ec1a exceeded it by 882,323. |
| Normalizer | The earlier `limits.spx` boundary passed. Nine earlier modules retained 66,495,752 forecast bytes. Adding 4,503,430 for `doc.spx` exceeded the limit by 3,890,318. The previous 148,453-byte gap at 034b9843d concerned a different module. |

The branch includes changes to scalar results, live loan events, record
fields, call lookup and view reads (#3281, #3284, #3290–#3292). These
application comparisons do not isolate any one change. The static entries
describe failed steps. Additional modules and later validation can raise
the complete requirement.

For #3299, select both `original_cap` and `original_receivers` in the
manual workflow while both owners still refuse during module forecasting.
It runs one additional ignored library test against the same disposable
image. This test takes the existing ShiftSim generator and Normalizer
manifest through their original receiver. It pins the manifest and flat
source directory using length-prefixed relative paths and file bytes.
The [reader](../../../scripts/opt3299_forecast.py) checks the selected
pass, actual component equations, the first over-budget step in the
compiler's order and the matching owner diagnostics before reporting a
sum. That sum uses already computed retained estimates, including modules
whose resolution never ran. It excludes later validation. Any change to
the fixtures, refusal stage or admission requires a new comparison.

### Recheck at e41f56a87

The [serial diagnostic job](https://github.com/wavect/semaprax/actions/runs/52120551998/job/161164192566)
restored the original 64 MiB image in a disposable checkout. LogLens49
passed. Catalog23 fit its 57,563,671 byte admission forecast and reached
authored module signature validation, which requested 29 bytes with five
left. This first refused reservation does not price the remaining work.

Both other owners stopped at `dependencies/std.data.json.doc/0.1.0/doc.spx`.
The [owner output](forecast-e41f56a87/owners.txt) matches the observed step
of the final pass. Summing the [priced rows](forecast-e41f56a87/rows.jsonl)
also includes modules the sequential check never reached.

| Owner | Rows | First step over 64 MiB | Sum of retained estimates | Retained shortfall |
| --- | ---: | ---: | ---: | ---: |
| ShiftSim15 | 16 | 57,107 | 73,696,711 | 6,587,847 |
| Normalizer | 12 | 3,162,094 | 72,799,175 | 5,690,311 |

The [component sums](forecast-e41f56a87/forecast.json) show 49,860,412
and 40,827,142 fixed bytes respectively before scratch retirement. The
combined call and shared-callee proof terms are 6,651,537 and 16,656,333.
These totals are forecast terms. They establish no removable allowance,
later validation cost, physical allocation, wall time or application fit.

To reproduce the reconciliation, run the following at the repository root.
The row file preserves all JSON lines of the original forecast log (SHA-256
`23ad79fc1264a365bb829dfbe4f06a6dea00ff5c476bd9c83d8b98670ae3a284`).
Only the three Cargo log lines are excluded.

```sh
dir=docs/evidence/opt-legacy-20261227/forecast-e41f56a87
python3 -B scripts/opt3299_forecast.py "$dir/rows.jsonl" "$dir/owners.txt" | cmp - "$dir/forecast.json"
```

### Paid backing and header comparisons at 65b541265

The [serial Linux job](https://github.com/wavect/semaprax/actions/runs/52123195611/job/161172602634)
passed the 12 selected library controls and production library Clippy.
The [recorded rows](backing-65b541265.txt) retain the separate payer, work
and through-release observations on this 64-bit target.

For #3336, immutable command declarations reduced the callee field from
24 to 8 bytes and the arena row from 120 to 104 bytes. The table occupies
544 static bytes, excluding linker padding, dispatch code and jump tables.
Each host dispatch pays 194 bytes and one work unit. Both payers gave
the same charges for the tested backing and payloads.

| Fixture | Current bytes | Trial bytes |
| --- | ---: | ---: |
| No calls | 16,864 | 16,816 |
| Dense | 24,376 | 23,368 |
| Mixed | 18,350 | 18,304 |
| Host | 16,884 | 17,030 |
| Alternating | 90,770 | 90,150 |
| Reused host, 16 passes | 264,744 | 267,800 |

For #3337, the packed initial edge masks saved 2,688 charged bytes on
510 edges with no live loans. They cost 1,392 more on an empty graph,
71,856 more with a single loan, 114,736 more on mixed rows, 142,704 more
on dense rows, and 196,880 more at 32 loans. At 33 loans the unchanged
fallback paid 392 additional bytes. The trial includes ordered publication
and termination rows. It excludes later terminal recomputation and endpoint
union. Neither trial changes production storage.

For #3339 the two-function fixture saved 6,192 bytes on each forecast arm
with or without an import. Pair payment rose by 576 bytes in both cases.
Full HIR construction requested 455,201 and 604,786 bytes respectively
through release. These observations cannot establish application admission.

### Original application limits at f1da761a0

The [Linux job](https://github.com/wavect/semaprax/actions/runs/52125834114/job/161181044786)
restored the 64 MiB ceiling and matching fallback. [LogLens passed](forecast-f1da761a0/owners.txt).
Catalog23 passed the 56,741,147-byte pre-charge and refused 471 bytes with
424 left in authored module signature validation. The specific operation
remains unknown. The two other applications failed during pre-charge.

| Owner | First refusal | Excess at that step | All retained estimates | Excess if all retained |
| --- | --- | ---: | ---: | ---: |
| ShiftSim15 | token.spx | 571,112 | 72,765,428 | 5,656,564 |
| Normalizer | utf8.spx | 656,892 | 67,917,789 | 808,925 |

The refusing step changed since `e41f56a87`. The amount by which a
single step missed the ceiling can grow as later steps become reachable.
The [full component sums](forecast-f1da761a0/forecast.json) show the
Normalizer shared-callee proof term falling from 10,303,510 to 6,109,436
bytes across the combined changes. That difference does not isolate a
single optimization. To reproduce the reconciliation from the JSON rows
and original application output (one empty trailing line omitted), run the
following at the repository root.

```sh
dir=docs/evidence/opt-legacy-20261227/forecast-f1da761a0
python3 -B scripts/opt3299_forecast.py "$dir/rows.jsonl" "$dir/owners.txt" | cmp - "$dir/forecast.json"
```

The [paired observations](forecast-f1da761a0/controls.txt) include cold
regressions. On both complete arms the alias filter cost an extra 34,566
bytes per pair at one or seven aliases. With 64 aliases the pair fell
from 2,807,362 to 623,408. Caching the first provider for one call cost
370 extra bytes per pair. For twenty calls at position 14 the pair fell
from 835,168 to 509,704.

For four local declarations (#3345) the measured receiver requested
17,276 then 16,314 bytes through release. For the 24-compiler-row case
(#3348) the corresponding totals were 33,004 then 26,859. In the 58-row
case, requested bytes fell from 59,640 to 54,171 while the charge rose
from 39,931 to 40,400 and peak live bytes stayed at 36,973. These separate
fixtures do not identify the Catalog23 refusal. Of 27 library controls,
26 passed. The source reconstruction correctly detected that the temporary
ceiling patch changed `src/workspace_graph.rs` from 229,877 bytes to
229,876. It requires the unmodified shipping checkout.

### What if the final module fits?

The #3365 observer keeps the older refusal-only selector. The additional
`original_cap_owner_outcomes` selector also captures completed pre-charges.
It uses the same sources, digest checks and application entry points.
A successful ShiftSim generation writes the two generated sources in a
private copy. The original source must remain unchanged on every outcome.

After every sorted module fits, the [reader](../../../scripts/opt3299_forecast.py)
checks the later validation window independently. The largest covered
function contributes 74 bytes per expression. The directory contributes
one target-specific carrier charge if nonempty, plus one entry per covered
function across all modules. The observer derives the two sizes from the
actual one- and two-entry layouts on that target. The reader checks the
whole prefix history, final pass marker, retained sum, peak and winning
term before accepting a completed pass. A live refusal has to name that
same forecast in the independent owner's output. Passing the Normalizer
manifest check still requires a separate functional run to qualify the
workload. An incomplete transcript grants no admission.

```sh
python3 -IB -m unittest discover -s scripts/tests -p test_opt3299_forecast.py
```

### Original limit at 47ba9f68f, including a failed reconciliation

The [original-limit job](https://github.com/wavect/semaprax/actions/runs/52132210312/job/161201498217)
passed all 53 selected library cases and 14 language cases. The
[owner output](forecast-47ba9f68f/owners.txt) and
[observation rows](forecast-47ba9f68f/rows.jsonl) disagree about the
first live Normalizer refusal. The reader rejected this pair. There is
deliberately no accepted forecast receipt for this revision.

The following sums use each live module row once. The shared-callee
column uses pass 1 retained components only. Both columns give cumulative
estimated bytes. Earlier values come from the f1da761a0 rows above.

| Application | Retained before | Retained after | Shared callee before | Shared callee after |
| --- | ---: | ---: | ---: | ---: |
| ShiftSim | 72,765,428 | 67,730,042 | 2,509,391 | 2,211,909 |
| Normalizer | 67,917,789 | 66,593,754 | 6,109,436 | 4,797,721 |

In ShiftSim, the fixed allowance fell by 1,572,864 for order and
3,145,728 for schedule (#3357). There were additional changes in JSON
dependencies. Normalizer's 66,605,360-byte precharge fit. The CLI
requested 43 bytes with 18 left during expected edge construction.
The diagnostic probe requested 208 with 145 left. #3365 changes the
probe to use the same charged reporting route as the CLI. ShiftSim
still refused the JSON module during the sorted forecast. LogLens passed.
Catalog passed the 56,492,983-byte precharge and later refused 240 bytes
with 54 remaining during fresh HIR resolution.

The [paired controls](forecast-47ba9f68f/controls.txt) isolate the
primitive signature path in #3361. The combined full and retained charges
changed from 62,008 to 49,614 for the cold case and 496,956 to 354,222
for the dense case. Mixed signatures fell from 100,760 to 98,954.
The record-only case grew from 123,200 to 125,372. A miss fell from
38,890 to 38,650. The observer separately reports physical requests
and peak live bytes. All five fixtures had zero live bytes after drop.

### 7bbb6ecdd, 27 December 2026

The [unchanged owners](forecast-7bbb6ecdd/owners.txt) and separate
[library observer](forecast-7bbb6ecdd/rows.jsonl) did **not** reconcile.
The [hosted job](https://github.com/wavect/semaprax/actions/runs/52138082901/job/161220317370)
rejected both mismatches. Keep these records as negative controls.

| Owner | Static forecast | Live stage | Production request / left | Library request / left |
| --- | ---: | --- | ---: | ---: |
| Normalizer | 65,890,998 | Synthetic AST peak | 785,301 / 630,171 | 785,301 / 629,539 |
| Catalog23 | 56,476,933 | Fresh HIR | 736 / 586 | 88 / 36 |

All floors were zero. [Catalog's library observation](forecast-7bbb6ecdd/catalog.json)
stopped at a different request. Its reported source location cannot
identify the production payer. Test-only members can affect size-based
billing. For example, on this target two test-only optional limits in
the prelude invocation occupy 32 bytes. Core provider acquisition bills
the embedded invocation and a separate receiver. That example cannot
explain the complete 632-byte difference. No adjustment is applied.

[Paired controls](forecast-7bbb6ecdd/controls.txt) reduced Normalizer's
full and retained modular estimate from 5,009,774 to 4,295,412 in each
arm. The suffix filter's forced eight-alias collision cost 2,551 extra
bytes. Avoiding impossible type paths saved 148 charged bytes in both
the function-only and mixed cases. Physical requests fell by 380 and
379 bytes respectively. LogLens49 passed. ShiftSim15 retained 65,651,320
bytes before a 1,722,196-byte resolve step crossed the original limit.

The #3387 diagnostic build observes the two original owners a second
time, with the ordinary compiler layout. The single inserted read occurs
after core settlement. The raw live diagnostics and first refusal fields
must agree with the unmodified owners. Test-only replay still authenticates
all module costs, pass ordering, static messages and stage receipts.
Keep its separate live values even if they differ. The original readers
without this second observation continue to reject the mismatches here.

## Two live layouts at d57ffc5cb

The [unchanged application run](https://github.com/wavect/semaprax/actions/runs/52143719655/job/161238384794)
passed [16 controls](forecast-d57ffc5cb/parameter-reads.txt) and captured
the [ordinary owners](forecast-d57ffc5cb/measure.txt) and
[shipping observer](forecast-d57ffc5cb/shipping.txt) under the original
67,108,864-byte ceiling. The job [failed comparison](forecast-d57ffc5cb/initial-reader.txt)
on a Rust callback location. The [offline report](forecast-d57ffc5cb/report.json)
uses reader b62842920 and the original bytes. Eight shipping and seven
forecast reader tests passed. No compiler was rebuilt for this replay.

The ordinary observer matched each uninstrumented live diagnostic.
The [library forecast](forecast-d57ffc5cb/forecast.txt) and
[Catalog trace](forecast-d57ffc5cb/catalog-trace.txt) agree on static
costs. Their live balances still differ. The reserved floors were zero.

| Owner | Static forecast | Live stage | Production request / left | Library request / left |
| --- | ---: | --- | ---: | ---: |
| Normalizer | 65,634,374 | Fresh HIR resolution | 104 / 41 | 1,088 / 609 |
| Catalog23 | 56,353,093 | Final HIR validation | 24,672 / 5,014 | 24,672 / 4,204 |

Normalizer first reported `src/bounded_output/identity_reservation.rs:101:8`.
Catalog reported [FnMut::call_mut](https://github.com/rust-lang/rust/blob/8bab26f4f68e0e26f0bb7960be334d5b520ea452/library/core/src/ops/function.rs#L166),
column 5, in rustc 1.97.1. The source file SHA-256 is
`de71bdb131d527fae027f1eb32fc98cbff261bdc471f6786bbd59d6759814cf3`.
Both readers recognize just that external tuple and leave the internal
payer unknown. Neither reads a path supplied by a trace. No live balance
adjustment was applied.

LogLens49 passed. ShiftSim15 retained 65,509,592 before sorted step 13.
Resolving `dependencies/std.data.json/0.1.0/json.spx` required 1,713,940,
putting the first refusal 114,668 over the cap. Across all 16 modules the
retained sum of 67,562,975 fell 149,984 since 7bbb6ecdd and remained
454,111 over. Normalizer retained 65,622,768, down 256,624. Validation
scratch added 10,582 and the directory added 1,024. Clearing that
forecast still left a live refusal.

For 65 direct parameter reads, #3386 removed 22,360 from each full and
retained estimate. The paired selector debit grew from 30,751 to 51,551.
The two arms together saved 23,920. Three reads saved 1,032 per arm and
cost 960 extra across the pair. The cold payment and through-release
physical observations stayed unchanged. For #3388 a zero-step caller
excluded 768 at a proof cost of 1,856. At 32 steps it excluded 19,200
at the same cost. Both 32-step observations allocated and freed
2,068,728 bytes with a peak of 171,740.

### Replaying the captured comparison

Use an external scratch directory for the files in
[forecast-d57ffc5cb](forecast-d57ffc5cb/). Restore the seven captured
text logs to their original `.log` extensions, omitting `initial-reader.txt`.
Keep the patch and image JSON files unchanged. Set `D` to this directory
and `READER` to the absolute scripts directory of b62842920. Start
in a separate clean checkout of the measured revision.

```sh
revision=d57ffc5cbebd3d4e02c88e7d207b33f32bda0b55
test "$(git rev-parse HEAD)" = "$revision" || exit 1
git apply --include=src/workspace_graph.rs --include=src/workspace_graph/diagnostics.rs docs/evidence/opt903-loan-release-20261113/application-ownership/cap64.patch
python3 -IB scripts/opt3372_catalog.py apply "$revision" "$D/measure.log" "$D/recreated.json"
cmp "$D/recreated.json" "$D/catalog-patch.json"
python3 -IB "$READER/opt3387_image.py" report "$revision" "$D" > "$D/replayed.json"
cmp "$D/replayed.json" "$D/report.json"
```

### Private formatting workers at 3a321fbf6

The [focused library job](https://github.com/wavect/semaprax/actions/runs/52152628155/job/161266886847)
passed all 27 selected cases. Its separate Rust SDK build failed. These
formatting measurements cover test-only, direct monomorphic tails. The
production lowering and public representation remain unchanged.

For #3392 the worker's typed body came from the original template and
operands, with the signature and inventory still borrowed from an
independent program. The ledger charged 27,808 bytes. Live storage peaked
at 24,070 bytes and fell to zero. Execution returned zero in 142 steps,
matching the ordinary oracle. The dedicated literal took 33.

For #3394 the private image built the signature, index entry, caller and
body from the original program. The separately resolved oracle supplied
only the comparison. Both examples returned zero. Byte charges for the
constructed pieces and allocator peaks for two separate image operations
are reported separately.

| Module | Signature | Index | Caller | Body | Clone peak | Clone with planning and validation peak | Literal / ordinary / oracle steps |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| store.receipt | 1,681 | 9,827 | 1,894 | 8,760 | 67,218 | 126,713 | 24 / 62 / 62 |
| report.stock | 2,587 | 9,941 | 2,683 | 21,274 | 112,094 | 242,478 | 28 / 109 / 109 |

The second peak includes a clone. Both measurements ended at zero live
bytes. Each constructed piece has its own budget boundary. Whole-module
site authentication, continuous reservation through planning, allocation
failure behavior and production fuel parity were still unverified in this trial.

## Local application results at 58bf1e667

The unmodified 128 MiB builder passed three selected Project tests on
arm64 macOS with Rust 1.98.0 and the single-threaded compiler settings
[recorded here](forwarding-93618a7c8/README.md). The native Catalog23
and ShiftSim15 tests passed their retained cases at O0 and O2. The
[portable ShiftSim check](../../../tests/project/standard_library/application_json/owned/shiftsim_portable.rs)
returned 728 under the interpreter, native C at O0 and O2 and Core Wasm.
The check requires identical results for reordered fields and an escaped
key, as well as rejection of a repeated key written two ways. The duplicate
must yield code 2, byte offset 14 and field 1. It also checks malformed
syntax and a separate domain error.

The CLI verified the Catalog Normalizer project with digest
`sha256:1c76cc13569dac44ac364bf5840962e35792deedf886227a0e51339c00758cbb`.
This check did not run its functional corpus. No paid agent trial ran.
The original [64 MiB measurements at 93618a7c8](forwarding-93618a7c8/README.md)
remain separate. LogLens49 passed there. Catalog23, ShiftSim15 and
Normalizer fit their forecasts and then refused live work.

### Disposition of the frozen comparisons

The two [pair-local](pair886/result.json) and two [fused](pair888/result.json)
revisions each refused both fixtures before the native assertions. Each
pair matched only eight of 48 checkpoints. We retired #886 and #888 as
historical comparisons. A new cap or later code would invalidate the
required pairs. The [later native observations](plan-3642d593e.txt)
cannot establish a saving for either change. The original application
qualification remains open.

## Ten focused compiler checks from 58bf1e667

The [local output](focused-58bf1e667.txt) records ten passes on arm64
macOS. The memory guard stopped an earlier attempt to compile the normal
library harness. For this run a disposable source copy excluded unrelated
test functions with `cfg(any())` and kept three imported test helpers as
ordinary functions. The selected tests, shipping functions and accounting
limits were unchanged. The same compiler settings as the application run
were used with paths remapped, warnings allowed and one test thread. This
is a reduced test image. It supplies no full-harness, lint or CI result.

* **Mode-six entry headers (#3398).** The two controls checked the
  full and retained estimates, including overflow, exact and short
  payments, nonempty owned payloads and conditional paths. On 2, 66, 14
  and 15 expressions the estimates fell by 192, 6,336, 1,344 and 1,440
  bytes respectively. Each pair of estimates paid 464 additional bytes
  for the calculation. All four construction measurements ended at zero
  live bytes. A smaller forecast cannot guarantee admission.
* **Project revision construction (#3399).** Both ordinary and typed
  reporting routes on the four-file `std-num-ratio-consumer` project
  reduced public prelude parse calls from eight to four. The four
  independent replay calls remain. Cached construction needed zero.
  This counter excludes initial comment-preserving parsing. Each route
  preserved its own graph bytes. Replacing the 818-byte forwarding
  allowance with 22,888 bytes of reporting controls predicted the typed
  total of 4,967,276 from 4,945,206 bytes and reproduced the digest.
  The [earlier Linux run](https://github.com/wavect/semaprax/actions/runs/52155791325/job/161277036563)
  compared these distinct graphs directly. No timing improvement was measured.
* **Loop renewal (#3415).** Both branch tests and the whole-family
  collector comparison passed. The table gives complete backing debits,
  work and requested heap bytes for the paired controls. Each route
  exercised the exact debit and refusals one byte or one work unit short.
  Heap requests matched in both arms. The skipped scans used stack
  arrays. These results do not identify a Catalog refusal.
* **Literal formatting (#3419).** Four private tests bound the complete
  fresh module, including prelude and unrelated declarations, before
  cleanup planning. They rejected unsupported sites and checked the
  inventory and operand bounds. The census alone required 624 bytes of
  budget and zero heap allocation. No generated helper can be published
  on this route. Continuous funding through planning, failure and fuel
  parity and production adoption remain separate work under #719.

| Loop case | Backing bytes before → after | Work before → after | Heap bytes in each arm |
| --- | ---: | ---: | ---: |
| Consuming body | 26,424 → 1,752 | 1,561 → 1,515 | 656 |
| Condition | 25,432 → 760 | 462 → 451 | 288 |
| Lexical condition | 25,432 → 760 | 516 → 505 | 288 |
| Nested ordinary loop | 1,864 → 1,864 | 2,041 → 2,041 | 720 |
| Outside join | 25,488 → 25,488 | 529 → 529 | 320 |

## Completed codec and Normalizer observations at 7c103c865

The [opt-in Project observer](../../../tests/project/plan_census/completed.rs)
ran on arm64 macOS using Rust 1.98.0 and the single-threaded build settings
above. The [counts and debits](plan-7c103c865.txt) bind each example’s
manifest and source inventory to the measured revision. For Catalog and
ShiftSim the capture starts **after** acquiring the authored Project.
It covers public derivation of the paired request and response codecs.
The independent verifier rebuilt and compared each bundle outside capture.
Normalizer used the reporting check. These are compiler operations. The
native functional cases ran separately at 58bf1e667.

| Operation | Mode | Prebound | Consumed | Outcome at 134,217,728 bytes |
| --- | ---: | ---: | ---: | --- |
| Catalog codec derivation | 1 | 108,795,637 | 127,948,364 | Succeeded |
| ShiftSim codec derivation | 1 | 110,327,019 | 133,745,551 | Succeeded |
| Normalizer first attempt | 1 | 117,144,618 | 134,216,750 | Refused |
| Normalizer retry | 2 | 81,369,005 | 106,420,401 | Succeeded |

Each attempt's stage sum and operation sum independently matched the debit.
The prebound is included in that debit. Do not add attempts, or subtract
a different mode’s prebound to estimate the 64 MiB deficit. The [original
limit](forwarding-93618a7c8/README.md) still refused all three.

| Operation | Successful owners | Prepared pairs | Rounds | RHS acquired / first acquired / identity hits | Certified suffix items | Replayed work | Physical borrowed right steps / tails |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Catalog | 95 | 16,159 | 55,198 | 14,344 / 14,344 / 14,344 | 24,695 | 123,475 | 5,940 / 743 |
| ShiftSim | 105 | 17,632 | 65,593 | 14,713 / 14,713 / 14,713 | 33,248 | 166,240 | 6,772 / 766 |
| Normalizer | 478 | 58,030 | 208,421 | 56,310 / 56,310 / 56,310 | 94,081 | 470,405 | 30,239 / 2,564 |

All aggregate counts were complete. Normalizer detail exceeded the row
capacity, and its totals include both attempts. The controls retain the
distinction between acquiring a packet and completing an observation.
These counts establish reach for #899 and #902. They cannot isolate
savings, certify the smaller limit or establish a runtime improvement.

For a clean, pinned checkout, set `GITHUB_SHA` to the verified commit and
select only the opt-in test below.

```sh
cargo test --locked --offline --no-default-features --features unstable-workflow-profiling \
  -p semaprax --test project -- --ignored --exact \
  plan_census::completed::completed_application_debits_and_plan_events \
  --test-threads=1 --nocapture
```

## Codec source inventory for #723 and #724

On December 27 the [two checked-in examples](../../../examples) produced the
same authored and candidate revision IDs as the [plan run](plan-7c103c865.txt).
The local profiling executable at `7c103c865` had SHA-256
`ee2f7c74acee67d873e289816548a82618e6773f073b321a3c4d0014b637d883`.
The [per-file inventory](../../../benchmarks/event-sim-tokens-v1/reports/codec-inventory-7c103c865.json)
includes file digests and tokenizer fingerprints. Each cell below sums
independently encoded files in one group.

| Example | Group | Files | Bytes | cl100k_base | o200k_base |
| --- | --- | ---: | ---: | ---: | ---: |
| Catalog | Manifest modules | 8 | 11,361 | 2,887 | 2,892 |
| Catalog | Manifest, plan and real command | 3 | 4,183 | 1,051 | 1,056 |
| Catalog | Complete replacement files | 2 | 56,278 | 16,783 | 16,824 |
| Catalog | Bundled dependencies | 10 | 57,204 | 17,110 | 17,129 |
| ShiftSim | Manifest modules | 7 | 21,503 | 5,507 | 5,620 |
| ShiftSim | Manifest, plan and real command | 3 | 4,155 | 1,045 | 1,074 |
| ShiftSim | Complete replacement files | 2 | 72,214 | 21,077 | 21,229 |
| ShiftSim | Bundled dependencies | 9 | 56,579 | 16,937 | 16,956 |

Manifest modules include the bootstrap entry point and tests. Both
replacement files contain authored schema alongside generated code. Their
counts overlap the original input. Subtracting token totals would also
lose boundary effects. These snapshots cannot establish how much an agent
wrote across attempts, which process produced a file or how much a provider
charged. Both trials still need matched accepted-task measurements.

To reproduce from the repository root, set `SPX` to the measured compiler
and `out` to an empty directory. Use Python 3.13 with tiktoken 0.12.0
and the two cached vocabularies.

```sh
for name in shiftsim-typed-record-successor catalog-scoped-record-successor; do
  root="examples/$name"
  "$SPX" json-codec "$root/semaprax.toml" --plan "$root/codec-plan.json" --output "$out/$name.json"
done
python3 -IB benchmarks/event-sim-tokens-v1/codec_inventory.py "$out"
```

A wrong bundle schema, an incorrect candidate hash on a plan entry and a
duplicate candidate source were each rejected independently on both examples.
This reader checks local consistency. It copies project revision labels from
the compiler output. They were compared separately with the earlier capture.

## Local statements and format workers at 184cbbd8a

[17 selected tests](focused-184cbbd8a.txt) passed on arm64 macOS with Rust
1.98.0. This was a reduced test executable, SHA-256
`949389b1ac38664bddcb0ee18a38ae2fd8b9c9ba8adeb37eff6b0598c0a5c5c4`.
An isolated source copy excluded unrelated test functions before compilation
to fit local memory. It retained the complete mode-six identity and format
census sources. The unfiltered library build and other targets are unverified.
The selected filters were the format image census, entry, function and
statement header tests and the parameter-storage predecessor reconstruction.

For #3428 the three-statement fixture reduced each full and retained HIR
estimate by 6,480 bytes. Computing both estimates together cost 13,288
bytes against 9,672 previously. HIR construction reached 13,597 live bytes
at the observation point and released all 238,141 requested bytes through
validation and destruction. The tests compared both estimates against the
previous calculation and checked exact, one-byte-short, floor and sticky
refusals. The zero-statement trial exposed a test error in the original run.
The first refusal depends on available room after the floor is reserved.

For #719 the first mixed trial exhausted one 64 MiB allowance by validating
multiple interpreter executions in a single invocation. Each fuel trial now
starts with fresh source and keeps the private program on its own ledger
until destruction. Both programs matched separately authored helper calls at
exact fuel and exhausted fuel one step below. The private calls used 62 and
85 steps versus 24 and 26 for the shipping literal operation. Expansion alone
reserved 26,226 and 32,734 bytes against 15,444 and 23,760 requested.
The whole invocations released every observed allocation. The shipping
operation still has different fuel and failure behavior. See the
[remaining publication requirements](../../CHECKED-LITERAL-FORMAT-V1.md).

## Supported builder limit and historical comparison

For #764, #765, #898, #899, #902 and #903 the maintainer accepted
application qualification at the supported default on December 27.
The [shipping limit](../../../src/workspace_graph.rs) was already
134,217,728 bytes before these checks. It caps cumulative compiler
reservations. It does not specify a process memory limit. The older
67,108,864-byte default survives in a diagnostic image and in individual
tests that explicitly require it. All explicit component limits, including
the whole 32-row caller, remain in force. No source, corpus, compiler
allowance or test assertion changed to admit the applications.

### Supported workloads

The [Catalog23 and ShiftSim15 tests](#local-application-results-at-58bf1e667)
passed at the supported default, including their native O0 and O2 checks.
The [paired codec measurements](#completed-codec-and-normalizer-observations-at-7c103c865)
retain the observed attempts, including the Normalizer retry. The
[shared-segment controls](../../ORDINARY-LEXICAL-PLAN-CURSOR-V1.md#focused-execution)
cover both representations, 80 matched invoices and the whole caller.
The whole caller alone reaches no paired comparisons. The codec and
Normalizer measurements at `7c103c865` observed respectively 14,344,
14,713 and 56,310 right-hand admissions with matching identity hits, and
24,695, 33,248 and 94,081 replayed observations. Normalizer totals span
both attempts. The [earlier matched comparison](../../ORDINARY-LEXICAL-PLAN-CURSOR-V1.md#matched-application-comparison-with-the-cursor-backing-fix)
measures the combined comparator changes. The
[original CLI49 test](../../../scripts/measure_opt903.py) also passed the
stricter diagnostic image below.

The unchanged [Normalizer test](../../../tests/useful_data/catalog_normalizer_application.rs)
[passed at b3a0a7299](normalizer-b3a0a7299.txt) with the default builder
on arm64 macOS and Rust 1.98.0. The interpreter matched 36 published
cases and both maximal responses under the 160,000,000-step envelope,
including 69,710 enriched bytes. The 14 source cases ran on the
interpreter, C11 at O0 and O2 and Core Wasm. The test also rejected its
deliberately altered implementations. The linker warned about compact
unwind table size for the CLI. The test executable had SHA-256
`47f2c46df97e5384cdfcff3008647371058925bc2e91b74ce537d7c07b5bbf76`.

```sh
cargo test --locked --offline --no-default-features -p semaprax --test useful_data -- --exact \
  catalog_normalizer_application::batch_boundaries_and_string_normalization_agree_across_backends \
  --test-threads=1
```

### Independent component checks

These are selected results at their own revisions. Some containing jobs
failed other checks. None establishes a green workflow on the PR head.

* **#764.** [9cc96ec1a](https://github.com/wavect/semaprax/actions/runs/52093101918)
  exercised complete allocation release, malformed census and short limits.
  [49828fe2a](https://github.com/wavect/semaprax/actions/runs/52104327575)
  checked old fitting receipts, both cache copies, owned children and the
  absence of root storage in independent inventories and plans.
  [407456c48](https://github.com/wavect/semaprax/actions/runs/52117638943)
  passed the exact module sum, one-short and cold versus warm source replay.
* **#765.** The [14 authority and scratch controls](#recheck-at-034b9843d)
  cover stale, duplicate, foreign and unwind paths. The five
  [view tests](../../PRIVATE-NOMINAL-LAYOUT-CLOSURE-V1.md) compare roots,
  verdicts and actual allocations to the saved per-caller index. The
  remaining nine cover invocation and scratch reuse through destruction.
* **#898.** At 49828fe2a the admitted HIR and six-field comparisons,
  hostile binding, imported targets and owned results passed.
  [526cb6362](https://github.com/wavect/semaprax/actions/runs/52114882361)
  passed the full closed-root mode-six estimate, allocation release,
  source binding, cold costs and short-limit controls. The joint inverse
  and whole pre-898 comparison failed there. Both passed at 407456c48,
  along with scoped production library Clippy with warnings denied.
* **#899 and #902.** The [comparator qualification](../../ORDINARY-LEXICAL-PLAN-CURSOR-V1.md#current-application-and-predecessor-controls-at-64-mib)
  records 294 passing controls and scoped production Clippy. The
  [event log](plan-7c103c865.txt) separates paid first heads, replay,
  foreign views, empty probes and fallback work in reached applications.
* **#903.** The [four-module and dense controls](../opt903-loan-release-20261113/README.md#december-11-recheck-of-the-four-module-and-dense-call-controls)
  preserve the original predecessor, the maximum later scratch charge,
  concurrent directory storage, cold and warm peaks and complete teardown.

### Historical run at 184cbbd8a

The [diagnostic driver](../../../scripts/measure_opt903.py) ran with
the same two-file cap patch as the earlier local run. The temporary
checkout was restored afterwards. All three forecasts fit. Live work
still refused with `SPX-G171` at a zero floor.

| Workload | Forecast | First refused stage | Requested | Remaining |
| --- | ---: | --- | ---: | ---: |
| Catalog23 | 54,935,509 | Fresh HIR resolution | 608 | 538 |
| ShiftSim15 | 66,115,949 | HIR expression and type lowering | 40 | 9 |
| Normalizer | 63,750,086 | HIR final validation | 24 | 21 |

LogLens49 passed at native O0 and O2. The Project test executable had
SHA-256 `36b00a6b2cd4bf3ad25adf1c481fc2c3241358e1b85d501d2d4a48c2c5a0b3c4`.
The CLI had SHA-256
`f02720611b15e0536ea0dc81442637223330460ef269243d0850ab91776e48cf`.
The three refusals preclude any claim of application recovery at 64 MiB.
These comparisons provide no timing, live-agent token or cost result.

### Declaration identity remains a separate measurement

The 16 declaration-backing checks passed at
[407456c48](https://github.com/wavect/semaprax/actions/runs/52117638943).
They include the owned-string oracle, wire compatibility, duplicate
identities, exact and one-short charges, stable keys, shared clone lifetime
and hostile inputs. The [18 earlier preparation runs](../opt785-application-preparation-20261113/README.md)
measure matched compiler allocation through refusal. Neither set measures a
live agent's cost on the same task before and after the representation
change. The [final decision](#final-opt-decisions-for-pr-3038) retires that comparison.

### Seven compiler rechecks at b3a0a7299

All [seven selected checks](compiler-b3a0a7299.txt) passed. Each ran in a
fresh process with a 16 MiB test thread stack. One reduced arm64 Rust
1.98.0 library build retained the tested modules and excluded unrelated
test functions in a disposable copy. The executable had SHA-256
`8f30bb562123c04484ad67a6a63d87d106709c95d8b69e4450cf71f3116bf439`.
The log names each selector and records every comparison row.

* **#764.** The cold and warm runs each prebound 504,266 and consumed
  712,278 bytes, with distinct stage costs. Both builds, comparisons
  and destruction released all 4,701,441 requested bytes.
* **#898.** The 64-call fixture retained a 549,252-byte HIR forecast
  versus 585,172 before. Its peak was 425,714 bytes. Resolution,
  validation and destruction released all 13,573,707 requested bytes.
  Both mode-six allocation checks and the complete 23-row comparison
  passed. The comparison includes regressions. For example, 64 headers
  and 128 groups in shape three cost 34,256,952 bytes in mode six
  versus 12,733,712 before #898 and 36,018,500 with the immediate
  linear lookup. That row includes 22,536,670 bytes of local fees.
* **#903.** The four-module forecast of 6,276,218 bytes includes 6,254,380
  retained, 21,534 simultaneous later scratch and 304 directory bytes.
  The independent predecessor forecast 6,418,504. Cold and warm peaks
  were 881,607 and 875,187 bytes. The cold process retained exactly
  6,420 bytes of prelude storage. The warm run released all 42,988,884
  requested bytes. The exact, one-byte-short and zero controls passed.
