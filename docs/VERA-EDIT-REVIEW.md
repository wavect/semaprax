# Vera V | Which proof did the edit take away?

Status: Comparative review.

Audience: verification and contract tooling contributors.

An agent repairs a broken identity function by returning zero. Changing
the postcondition to true now makes the implementation verify. Both
tools show that the old clause disappeared. **SEMAPRAX also shows
that the replacement permits a result the previous caller could reject.**
The distinction matters when an agent reads only an overall success
flag or a count of lost proofs.

[Reproduce the trial](../benchmarks/cross-language-v1/vera/README.md#speculative-edits-and-generated-trials) ·
[Local observations](../benchmarks/cross-language-v1/vera/edit-local.json) ·
[Preview CLI](../scripts/graph_review/PREVIEW.md) ·
[Trial CLI](../scripts/graph_review/TRIALS.md) ·
[Filesystem comparison](../scripts/graph_review/TOPOLOGY.md)

## Upstream review

The study inspected [Vera main at 8002da3](https://github.com/aallan/vera/tree/8002da37a1d07531b062e543ecf0e3c5e472f6ae),
57 commits beyond the [release source](https://github.com/aallan/vera/tree/3f74d772768ed6d227018174e2dceb526170379f),
and screened the titles of 100 open issues and eight PRs. All executable
comparisons below use the released **veralang 0.2.11**. These sources
describe different stages of development.

| Upstream design or proposal | Consequence for SEMAPRAX |
| --- | --- |
| [Speculative verification](https://github.com/aallan/vera/blob/v0.2.11/vera/lsp/extensions.py#L138-L288) uses the current verification session without publishing its hypothetical document. It separates presentation categories from a second check for lost proofs, including moved obligations. | Regenerate both graphs independently. Match declaration IDs, instantiated types, clause structure and argument positions. A source line shift can leave a proof intact. A removed clause still needs an independent compatibility decision. |
| [Proposed edits](https://github.com/aallan/vera/blob/v0.2.11/vera/lsp/workflows.py#L216-L281) combine verification and the decision to offer an edit. [#2057](https://github.com/aallan/vera/pull/2057) explores moving verification off the editor thread. | The SEMAPRAX command is a local read-only preview. Explicit incomplete states prevent one fast phase from standing in for every check. It has no editor apply step, warm session or measured interactive latency advantage. |
| [#2062](https://github.com/aallan/vera/issues/2062) and [#2063](https://github.com/aallan/vera/pull/2063) propose checking obligations against an earlier specification. [#1893](https://github.com/aallan/vera/issues/1893) motivates safe self-repair. | Run the existing baseline comparison alongside two independent body proofs. Separate the candidate's proof status, the change in obligations and the input/output relation. |
| [Contract-directed testing](https://github.com/aallan/vera/blob/v0.2.11/vera/tester.py#L342-L430) can deliberately exercise verified functions. [#440](https://github.com/aallan/vera/issues/440) tracks more input classes and test strategies. | Generate inputs satisfying every supported precondition, record every submitted argument and result, and leave unsupported, unknown and empty domains visible. No number of successful samples proves a universal claim. |
| [Effect propagation](https://github.com/aallan/vera/blob/v0.2.11/vera/lsp/workflows.py#L799-L915) follows transitive callers and considers handlers. [#1292](https://github.com/aallan/vera/issues/1292) and [#1750](https://github.com/aallan/vera/issues/1750) discuss identity and polymorphic effects. | Within the admitted filesystem subset, compare every direct edge on a walk to an operation. Retain exact effect tokens and owner counts even when the representative path looks identical. Vera covers a broader algebraic effect system. |
| [#523](https://github.com/aallan/vera/issues/523) requests budgeted context. | Report actual output costs and reject an over-budget result instead of returning an incomplete change inventory. |

## Seven matched edits

The fixtures use a one-argument `score` with an identity guarantee. The
SEMAPRAX module also contains an unchanged zero-returning entry point.
The move inserts one blank line. The repair starts at the failing body.
Weakening and restriction both start at the original identity and replace
its body with zero. Each pair uses a fresh Vera verification session with
the old source as its baseline. SEMAPRAX regenerates both reports from
source, verifies the full evidence and returns a compact response.

| Edit | Vera proof regressions | SEMAPRAX result | Vera | Compact | Full |
| --- | ---: | --- | ---: | ---: | ---: |
| No change | 0 | Clear | 46 | 82 | 4,159 |
| Insert a blank line | 0 | All seven obligations retained | 182 | 83 | 4,161 |
| Return zero | 1 | Lost postcondition proof | 134 | 118 | 4,588 |
| Move and return zero | 1 | Same loss after the move | 232 | 115 | 4,585 |
| Restore identity | 0 | Recovered the proof | 85 | 118 | 4,588 |
| Return zero and weaken the guarantee | 0 | Allows a new result | 115 | 137 | 4,552 |
| Return zero and require zero | 0 | Removes legal inputs | 112 | 137 | 4,552 |
| **Total response tokens** | | | **906** | **790** | **31,185** |

The last three columns use `cl100k_base`. On `o200k_base` the corresponding
totals were 940, 796 and 31,664. Each response is compact UTF-8 JSON with
sorted keys and one trailing newline. The Vera object is the public
speculative response without transport framing. SEMAPRAX's compact report
includes the digest of the much larger evidence and both decision types.
The languages inventory different obligations. Two in Vera correspond
to one function with two contract clauses. SEMAPRAX also checks expression
safety, a nonempty domain and an unchanged entry point.

**Line movement accounts for the aggregate saving.** The two moves cost
414 Vera tokens and 198 compact SEMAPRAX tokens. Across the other five
edits Vera used 492 and SEMAPRAX used 592. Vera retains moved obligations
in its presentation rows and separately recognizes whether any proof
was lost. SEMAPRAX suppresses position-only changes. Its compact output
is shorter in three of seven cases. Full evidence is useful for audit,
expensive as routine agent context and unnecessary for reading the decision.

If both complete source files are sent afresh for every edit, their
individual `cl100k_base` counts sum to 509 for Vera and 862 for SEMAPRAX.
Adding those to the responses gives **1,415 for Vera and 1,652 for
SEMAPRAX**. An editor with a cached baseline has a different cost model.
These figures do not include a system prompt, conversation history,
tool wrappers, cached billing or transport headers. They measure neither
wall time nor model performance.

## Does execution challenge the proof?

The same four versions of `score` ran through Vera's `test --distrust`
with `--trials 6` and through generated SEMAPRAX interpreter trials.
The table excludes SEMAPRAX's separate `main`. The generators choose
their own inputs and use different execution engines. The requested Vera
setting does not determine the observed count.

| Source | Vera 0.2.11 | SEMAPRAX |
| --- | --- | --- |
| Identity | Nine trials passed | Five returned successfully |
| Wrong body | E500 before sampling | Proof refuted and four of five trials failed |
| Guarantee replaced by true | Skipped as trivial | All five returned zero |
| Require zero | One trial passed | One trial passed |

SEMAPRAX tried the signed 64-bit endpoints and −1, 0 and 1 where legal.
The wrong body passed at zero. The weakened body passed on **every**
sample despite disagreeing with identity on four. The restricted program
also passed every admitted sample. A passing test run therefore cannot
replace the earlier specification. In the other direction, a skipped
test is not a missed compiler diagnostic. Vera already diagnosed the
wrong body before testing.

The two complete captures matched byte for byte, including the tool
identities, all comparisons and trial evidence. Only one copy is
committed. The captured run used a private macOS sandbox with network
access denied. Reproduction requires the pinned dependencies and cached
tokenizer data, and the same compiler bytes for exact replay.

## Reusing checked source

The new [single-replacement adapter](../scripts/graph_review/PREVIEW.md#preview-a-replacement-against-a-cached-baseline)
reconstructs an exact candidate from a known baseline, a range and inserted
text. The [transport capture](../benchmarks/cross-language-v1/vera/edit-transport.json)
counts each distinct baseline once, including the failing version used
to start the repair. Every packet carries the full old-source digest.
For both languages we reconstructed each candidate and checked exact
bytes. On SEMAPRAX we also executed every packet preview and matched
the original compact responses byte for byte. The Vera packet numbers
model an external adapter around the same full-source requests.

| Total input and response cost | SEMAPRAX cl100k | Vera cl100k | SEMAPRAX o200k | Vera o200k |
| --- | ---: | ---: | ---: | ---: |
| Resend both sources | 1,652 | 1,415 | 1,658 | 1,449 |
| Cache old sources, send complete candidates | 1,347 | **1,230** | 1,353 | **1,264** |
| Cache old sources, send replacements with hexadecimal digest | 1,319 | 1,442 | 1,325 | 1,476 |
| Cache old sources, send replacements with Base64 digest | **1,272** | 1,357 | **1,270** | 1,383 |

The final SEMAPRAX total on cl100k comprises 123 baseline tokens,
359 replacement tokens and 790 response tokens. This saves 380 tokens
relative to resending both files. Caching alone accounts for 305 of
those. The shorter digest encoding preserves all 256 bits. Vera's
small candidates make whole-file transmission cheaper in this trial.
Comparing the cheapest tested options, Vera leads by 42 cl100k tokens
and six o200k tokens. Changes in file size, edit locality or interaction
pattern can change the ranking.

## When another call route matters

Suppose `run` calls `leaf`, which reads a file and creates another.
A helper `detour` also calls `leaf` but is unreachable from `run`.
Changing the root body from `leaf()` to `leaf() && detour()` preserves
the direct path, the set of reachable effect tokens and the number of
operations owned by `leaf`. It adds `run → detour` and `detour → leaf`
for **both** effects. The [live graph test](../scripts/graph_review/test_capability_topology.py)
checks those additions without executing filesystem operations. Short
circuiting still controls whether the second call runs.

The algorithm intersects forward reachability from the root with reverse
reachability from each effect's operation owners. It keeps cycle edges
without enumerating infinite walks. It collapses duplicate caller/callee
edges and counts repeated host operations separately. It cannot detect
every argument change, repeated call to the same callee, or exchange of
sites with equal counts. A policy change can create a new violation
without a code change. Those observations stay separate.

## Review boundaries

A proof loss can mean blocked work, an incomplete result or a concrete
failure. A removal has no after-status. Replacing a clause with another
that happens to be equivalent still warrants examining the change.
Only the body profile checks old-to-new contract compatibility and only
within its admitted relation fragment. Calls, induction and templates
report compatibility as unchecked. The preview refuses ambiguous
duplicate alignments. The trial generator supports pure scalar bodies
and samples individual boundaries, without exhaustive combinations.

Earlier studies cover [baseline contracts](VERA-REVIEW.md),
[body verification](VERA-BODY-REVIEW.md), [call chains](VERA-CALL-REVIEW.md),
[recursive proofs](VERA-INDUCTION-REVIEW.md) and
[production countdown images](PRODUCTION-COUNTDOWN-REVIEW.md).
The current evidence does not extend the native proof to arbitrary programs
or establish a language-wide ranking.

## OPT work

| Issue | Scope |
| --- | --- |
| [#1633](https://github.com/wavect/semaprax/issues/1633) | Compare proof outcomes across edits by persistent declaration |
| [#1632](https://github.com/wavect/semaprax/issues/1632) | Separate lost proofs from moved, edited and deleted obligations |
| [#1634](https://github.com/wavect/semaprax/issues/1634) | Give agents a bounded explanation of lost proofs |
| [#1637](https://github.com/wavect/semaprax/issues/1637) | Generate checked scalar inputs from complete preconditions |
| [#1635](https://github.com/wavect/semaprax/issues/1635) | Independently exercise proved functions and attribute trial failures |
| [#1638](https://github.com/wavect/semaprax/issues/1638) | Make contract-directed trials reproducible within a response budget |
| [#1640](https://github.com/wavect/semaprax/issues/1640) | Inventory all reachable filesystem call edges and operation counts |
| [#1639](https://github.com/wavect/semaprax/issues/1639) | Detect changed effect routes even when a shortest witness survives |
| [#1636](https://github.com/wavect/semaprax/issues/1636) | Provide exact replay and a compact filesystem topology report |
| [#1641](https://github.com/wavect/semaprax/issues/1641) | Regenerate before and after proof reports from source in private scratch |
| [#1642](https://github.com/wavect/semaprax/issues/1642) | Catch verified edits that silently weaken the specification |
| [#1645](https://github.com/wavect/semaprax/issues/1645) | Compare Vera speculative verification with SEMAPRAX on actual source edits |
| [#1643](https://github.com/wavect/semaprax/issues/1643) | Measure compact edit feedback for both losses and recoveries |
| [#1644](https://github.com/wavect/semaprax/issues/1644) | Check generated test coverage against Vera distrust trials |
| [#1646](https://github.com/wavect/semaprax/issues/1646) | Publish a reproducible agent review workflow and gap analysis |
| [#1647](https://github.com/wavect/semaprax/issues/1647) | Send exact source edits against a pinned baseline for proof preview |
