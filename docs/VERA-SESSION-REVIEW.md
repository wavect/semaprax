# Vera VI | What can an editor reuse safely?

Status: Comparative review.

Audience: verification and contract tooling contributors.

**The most useful result was a disagreement about success.** Replace an
identity function with a constant zero and its proof fails. Then change
the postcondition to `true`. The new implementation verifies, yet a caller
that relied on identity can now receive a different result. The VS Code
command flags the first edit as a lost proof and the second as a specification
break. Both leave the saved program and the proposed text alone.

[Reproduce the trials](../benchmarks/cross-language-v1/vera/README.md#repeated-edits-effect-proposals-and-the-editor) ·
[Prior paired edit study](VERA-EDIT-REVIEW.md) ·
[Local session](../scripts/graph_review/SESSION.md) ·
[Effect proposal](../scripts/graph_review/FRONTIER.md)

## Upstream review on 2026-12-20

The comparison pins [Vera v0.2.11](https://github.com/aallan/vera/releases/tag/v0.2.11)
for execution. [Main at 8002da3](https://github.com/aallan/vera/tree/8002da37a1d07531b062e543ecf0e3c5e472f6ae)
was 57 commits ahead. The review revisited the release code, 100 open
issue titles and eight open pull requests. The release, main revision
and sampled titles had not changed since the preceding study. Proposals
are design inputs only.

| Upstream behavior or question | SEMAPRAX decision and its cost |
| --- | --- |
| [Vera speculative edits](https://github.com/aallan/vera/blob/v0.2.11/vera/lsp/extensions.py#L242-L289) reuse the document's path and compare obligations against a baseline. This matters for imports and source positions. | Refuse project files in the new command. Standalone buffers need no module lookup on a user-controlled path. Projects still need the existing project-aware tools. |
| [The verification session](https://github.com/aallan/vera/blob/v0.2.11/vera/obligations/session.py) can replay work at function granularity. [PR #2066](https://github.com/aallan/vera/pull/2066) proposes sharing parsed library sources across work. | Share one proved baseline in an opt-in session. Check identity before and after each request. Recompute every candidate, even an identical buffer. This leaves latency on the table and makes the reuse boundary easy to test. |
| [PR #2057](https://github.com/aallan/vera/pull/2057) explores separating foreground checks from slower verification. | The explicit preview has its own cancellable subprocess. Keep proof decisions separate from live diagnostics. A successful parse never clears a proof warning. |
| [Self-repair #1893](https://github.com/aallan/vera/issues/1893) and [contract strength #2062](https://github.com/aallan/vera/issues/2062) raise the risk of making a weaker promise easy to prove. | Show the contract relation alongside changed obligations. In the matched restrict and weaken edits Vera reports clause turnover and a successful new proof. SEMAPRAX names the lost inputs or added results. |
| [Caller propagation and row rewriting](https://github.com/aallan/vera/blob/v0.2.11/vera/lsp/workflows.py#L856-L1018) are separate operations. [Handler identity #1292](https://github.com/aallan/vera/issues/1292) and [effect variables #1750](https://github.com/aallan/vera/issues/1750) illustrate why textual similarity alone is insufficient. | Traverse checked direct calls by stable identity. Stop at an exact declared token. Keep missing module permission separate. Decline imports, templates and unsupported calls. The trial does not cover handlers, aliases or row polymorphism. |

## Six edits against one proved function

The two runs used the released Vera Python API and local SEMAPRAX
Python proof tools with the real compiler. Each language used its own
equivalent single-function fixture and fixed path. SEMAPRAX also needs
a main function. Each fresh session built its own baseline. The reused
session built one baseline and saw the six candidates in order. Repair of
an already failing baseline belongs to the [seven-pair study](VERA-EDIT-REVIEW.md)
and cannot share this starting proof.

| Sum of timed calls, seconds | Fresh sessions | Reused session |
| --- | ---: | ---: |
| SEMAPRAX, first run | 13.794 | 8.788 |
| SEMAPRAX, replay | 13.743 | 8.847 |
| Vera, first run | 0.609 | 0.320 |
| Vera, replay | 0.611 | 0.322 |

[First capture](../benchmarks/cross-language-v1/vera/session-local.json) ·
[Second capture](../benchmarks/cross-language-v1/vera/session-replay.json)

Sum each row's initialization and preview durations. Add the single
initialization for the reused column. These values include verification
and SEMAPRAX compiler subprocesses. They exclude editor transport,
outer Python startup, fixture preparation and token counting. Fresh runs
always precede reuse. The small fixed workload and two runs cannot predict
interactive latency on other projects. The tools do different work.
SEMAPRAX regenerates checked graphs and compares allowed input and result
sets as well as running body proofs. Vera was much faster on this workload.

SEMAPRAX made **12 snapshot checks fresh and 7 with reuse**. In each
mode all six candidates were checked. Vera's candidate counters reported
one function replay for the unchanged text and one verification per other
edit. The benchmark requires byte-identical fresh and reused full SEMAPRAX
reports, matching exit codes and identical serialized Vera replies within
each run. Replay checks these bindings again across runs. Cache statistics
and wall time may vary. A snapshot check can contain many solver operations.

| Edit | SEMAPRAX finding | Compact cl100k tokens | Vera cl100k tokens |
| --- | --- | ---: | ---: |
| Unchanged | Clear | 82 | 46 |
| Insert a leading blank line | Clear | 83 | 182 |
| Return zero | Lost proof | 118 | 134 |
| Move and return zero | Lost proof | 115 | 232 |
| Return zero and weaken the guarantee | Added result | 137 | 115 |
| Return zero and narrow the input | Removed input | 137 | 112 |
| **Total** | | **672** | **821** |

The six compact replies used 18.1% fewer cl100k tokens in aggregate.
The o200k totals were 677 and 851. Vera used fewer tokens on three of
the six edits. Moving a declaration accounts for much of the aggregate
difference. Replies expose different information. SEMAPRAX full receipts
cost 26,597 cl100k tokens. The six baseline-relative packets add 311
tokens before session framing. These are response and packet counts,
not end-to-end editor or model costs. The VS Code command sends both
buffers over local binary stdin and shows additional explanatory text.

## Editor and session trust

[VS Code 1.140.0 development host evidence](../benchmarks/cross-language-v1/vera/editor-local.json)
covers a real local command in a disposable profile. A generated trusted
fixture kept both unsaved edits byte-for-byte, and the saved file stayed
unchanged. The host test checks the returned report, dirty state, document
version and file inventory. Mock tests separately exercise trust refusal,
supersession, editor switching, source drift and configuration changes.
The [wire contract](VSCODE-SAVED-SOURCE-ADAPTER-V1.md#unsaved-proof-preview)
specifies the boundaries. No marketplace build, remote workspace or Windows
process-control claim follows from this test.

The VS Code command starts fresh each time. The reusable process is a
separate opt-in API for agents. The caller chooses trusted tools and a
private scratch directory. Version checks order accepted requests.
An unproved baseline cannot seed reuse. Explicit verification recomputes
both sides. A full receipt is evidence only. None of these routes change
the compiler, prove generated machine code or apply source edits.

## What callers need to change

The [effect trial](../benchmarks/cross-language-v1/vera/effect-local.json)
uses a diamond. Both branches call the leaf, the root calls both branches
and one unrelated function calls neither. Vera uses `IO` and SEMAPRAX
uses `network.read` to test propagation. They do not model equivalent
runtime capabilities. The driver calls Vera's released traversal and row
rewriter and verifies original and proposed text. It never asks an editor
to apply changes.

| Fixture | Vera traversal | Vera rewrites | SEMAPRAX missing | SEMAPRAX covered |
| --- | ---: | ---: | ---: | ---: |
| All undeclared | 4 | 4 | 4 | 0 |
| Right and root already declare the token | 4 | 2 | 2 | 2 |

The selected changes agree. SEMAPRAX adds the shortest path to each
reported definition, a separate permit decision and an exact replay
check. One covered branch cannot hide an uncovered caller on the other
branch. Proposing `network.read.extra` treats both existing declarations
as different and reports a missing permit.

The compiler rejected changing the leaf alone with `SPX-E102`, accepted
changing the leaf and left together, and rejected replacing the module
permit with the longer token with `SPX-E101`. The proof of usefulness here
is the agreement with these three checks. No network request or other
effect ran. The analysis cannot establish arbitrary token legality or
infer what the user intended to authorize.

## Tracked changes

| OPT issue | Scope |
| --- | --- |
| [#1648](https://github.com/wavect/semaprax/issues/1648) | Review unsaved .spx edits in VS Code without applying them |
| [#1649](https://github.com/wavect/semaprax/issues/1649) | Keep proof executables outside workspace control |
| [#1650](https://github.com/wavect/semaprax/issues/1650) | Discard stale proof results after edits, saves and editor switches |
| [#1651](https://github.com/wavect/semaprax/issues/1651) | Reuse a verified baseline for repeated proof previews |
| [#1652](https://github.com/wavect/semaprax/issues/1652) | Bind proposed caller impact to checked graphs and compact replay |
| [#1653](https://github.com/wavect/semaprax/issues/1653) | Protect proof sessions against stale or malformed edit streams |
| [#1654](https://github.com/wavect/semaprax/issues/1654) | Render proof losses and contract breaks as separate editor findings |
| [#1655](https://github.com/wavect/semaprax/issues/1655) | Prove warm and cold preview agreement across all profiles by replay |
| [#1656](https://github.com/wavect/semaprax/issues/1656) | Trace proposed effect declarations back to affected callers |
| [#1657](https://github.com/wavect/semaprax/issues/1657) | Reject ambiguous effect propagation across unsupported boundaries |
| [#1658](https://github.com/wavect/semaprax/issues/1658) | Frame exact editor buffers for a private proof run |
| [#1659](https://github.com/wavect/semaprax/issues/1659) | Bound editor proof subprocesses and cancel superseded work |
| [#1660](https://github.com/wavect/semaprax/issues/1660) | Measure repeated checks against a live Vera verification session |
| [#1661](https://github.com/wavect/semaprax/issues/1661) | Check the editor command in an isolated extension host |
| [#1662](https://github.com/wavect/semaprax/issues/1662) | Check proposed effect frontiers against compiler decisions |
| [#1663](https://github.com/wavect/semaprax/issues/1663) | Publish reproducible editor, session and effect evidence |
