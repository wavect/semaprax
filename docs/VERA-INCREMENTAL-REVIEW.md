# Vera VII | What must a verifier repeat after an edit?

Status: Comparative review.

Audience: verification and contract tooling contributors.

**The largest reduction in proof work came from reusing individual
function results.** Over five edits to eight independent identity functions,
the SEMAPRAX body engine reduced solver calls from 264 to 54. It still
checked each candidate with the compiler and reran contract comparison.
The timing gain was smaller than the reduction in solver work. Compiler
launches, binary hashing and counterexample replay remained significant.

[Reproduce the measurements](../benchmarks/cross-language-v1/vera/README.md#incremental-verification-and-the-private-worker) ·
[Prior baseline study](VERA-SESSION-REVIEW.md) ·
[Cache rules](../scripts/graph_review/INCREMENTAL.md) ·
[Editor protocol](VSCODE-SAVED-SOURCE-ADAPTER-V1.md#optional-persistent-proof-worker) ·
[Strength review](../scripts/graph_review/STRENGTH_PREVIEW.md)

## Upstream review, 2026-12-20

The [release](https://github.com/aallan/vera/releases/tag/v0.2.11) and
[main revision](https://github.com/aallan/vera/tree/8002da37a1d07531b062e543ecf0e3c5e472f6ae)
were unchanged from the previous review. The live listing still had
100 open issues and eight open pull requests. The experiments used
`veralang==0.2.11`. No timing here includes unreleased changes.

| Vera design or discussion | Implication for SEMAPRAX |
| --- | --- |
| [VerificationSession](https://github.com/aallan/vera/blob/v0.2.11/vera/obligations/session.py) combines a long-lived solver with per-function reuse. It records how many functions verified and replayed. | Keep proof rows separate from solver state. Count graph, body, solver and compiler hash work separately. A smaller obligation count cannot explain total elapsed time. |
| [Cache dependency analysis](https://github.com/aallan/vera/blob/v0.2.11/vera/obligations/cache.py) includes source locations, program context and the transitive interfaces read by contracts. A callee's postcondition can itself rely on another declaration. | Admit only persistent, call-free, effect-free functions with complete proofs. Recompute callers. Use the complete checked node, the rest of the module's non-function context, compiler and proof tools as inputs. No cache hit may stand in for replay of a counterexample. |
| [PR #2066](https://github.com/aallan/vera/pull/2066) identifies repeated parsing of the same selected library buffer. Sharing the wrong selection could corrupt source spans. | Reuse the same checked graph within one body snapshot for proof and edit alignment. A new candidate still requires a new graph. Explicit receipt verification still takes the original cold path. |
| [PR #2057](https://github.com/aallan/vera/pull/2057) explores avoiding editor stalls when verification takes longer than checking. | Give explicit proof work its own cancellable process. Limit reuse to one active document, retain no proof authority in the extension and preserve the original single-request default. |
| [Issue #2062](https://github.com/aallan/vera/issues/2062) considers weak contracts and deliberately broken bodies. [Issue #1893](https://github.com/aallan/vera/issues/1893) considers self-repair. | Independently check whether one input allows multiple results. An unchanged guarantee can be compatible with the earlier revision and still admit unintended behavior. |

## Separating proof work from process time

[First multi-function capture](../benchmarks/cross-language-v1/vera/incremental-local.json) ·
[Repeat](../benchmarks/cross-language-v1/vera/incremental-replay.json)

Each language gets eight integer identity contracts. SEMAPRAX has
an additional entry point. In order, the benchmark resubmits the baseline,
inserts a blank line before function seven, returns zero there, keeps zero
and weakens that function's postcondition, then restores the original.
Each candidate is compared with the same original proof. The two SEMAPRAX
modes must reproduce the complete independently regenerated report for
each candidate byte for byte. The released Vera speculative reply must
equal its own fresh result. Cross-language agreement on output format is
neither expected nor used as an oracle.

| SEMAPRAX work including initialization | Baseline reuse only | Incremental body mode |
| --- | ---: | ---: |
| Compiler graph invocations including replay | 13 | 7 |
| Function proof calls | 54 | 11 |
| Body solver calls | 264 | 54 |
| Individual proved rows reused | 0 | 43 |
| Compiler executable hashes | 31 | 25 |
| Time hashing the compiler, first run | 2.428 s | 1.948 s |
| Elapsed time, first run | 7.459 s | 5.040 s |
| Elapsed time, repeat | 7.410 s | 5.063 s |

Each version builds six snapshots including initialization. The seventh
graph in the incremental run belongs to a replay wrapper for the broken
body. Of the 11 function proofs, nine ran on initialization and one on
each substantive change. The spacing edit left all checked function inputs
unchanged. An unproved body never seeded reuse. Fresh contract comparison
still detected the widened result set when the next proof succeeded.

Vera reported 29 replays and 11 verifications across 40 candidate function
visits. The spacing edit replayed six functions. Changing the body after
that edit led to eight fresh verifications in this run. These counters
refer to functions, not individual solver calls. Including its initial
verification, Vera took **0.465 s and 0.458 s**. It remains faster here.
SEMAPRAX spends about 39% of the first incremental run hashing the local
192 MiB debug compiler. Keeping those checks preserves tool drift detection.
Vera runs in process. SEMAPRAX also recompiles candidate graphs, compares
allowed inputs and results, and calls the interpreter to reproduce a fault.

Both studies use one local machine, a fixed order and two repetitions.
The multi-function comparison times instrumented calls after imports
and excludes the differential oracles. It is not a compiler throughput
test or a prediction of interactive latency across projects.

## Response size

[Compact measurements](../benchmarks/cross-language-v1/vera/incremental-costs.json) ·
[Packed measurements](../benchmarks/cross-language-v1/vera/packed-local.json) ·
[Use the format](../scripts/graph_review/PREVIEW.md#pack-a-compact-reply-for-an-agent)

The initial aggregate hid a weakness. The blank-line edit moved two
declarations in Vera's source. Without that case, the ordinary SEMAPRAX
replies were longer in aggregate. The optional `p1` representation replaces
repeated field names with a fixed order, counts changed rows by kind and
encodes the same full receipt digest in Base64. It preserves the decision
in plain text. The sender checks exact reconstruction before returning
anything. The experiment rechecked all 12 captured responses and measured
the following cl100k tokens.

| Multi-function edit | Ordinary compact | Packed | Vera |
| --- | ---: | ---: | ---: |
| Unchanged | 83 | 43 | 46 |
| Blank line | 84 | 44 | 326 |
| Broken body | 118 | 75 | 136 |
| Weakened guarantee | 147 | 86 | 117 |
| Restore | 83 | 43 | 46 |
| **Total** | **515** | **291** | **671** |
| **Without blank line** | **431** | **247** | **345** |

With o200k, the corresponding totals were 522, 285 and 692. Excluding
spacing gave 436, 242 and 361. The seven earlier one-function edits used
790, 485 and 906 cl100k tokens. The packed form is smaller here even when
the unchanged cases are removed. A new receiver must learn the format.
The counts omit that one-time cost, input bytes and any surrounding model
conversation. The compared systems expose different evidence. Packing is
an opt-in conversion of a previously generated response. It neither
verifies the program nor authenticates untrusted replies.

## Six previews through the binary channel

[Cold and warm processes](../benchmarks/cross-language-v1/vera/worker-local.json) ·
[Repeat](../benchmarks/cross-language-v1/vera/worker-replay.json) ·
[VS Code development host](../benchmarks/cross-language-v1/vera/worker-host.json)

The separate process test uses the prior study's one-function edits.
Each of six fresh invocations receives a saved file and a candidate.
One persistent invocation receives the same first pair and five
candidate-only frames. It uses incremental body mode. This comparison
combines startup, baseline reuse, graph sharing and row reuse. It cannot
assign a separate time saving to each.

| Metric | Six independent processes | One worker |
| --- | ---: | ---: |
| First run, including shutdown | 13.688 s | 6.738 s |
| Repeat | 13.670 s | 6.728 s |
| Input bytes | 2,205 | 1,315 |
| Output bytes | 3,475 | 3,667 |
| Total bytes | 5,680 | 4,982 |

Wall time fell about 51%. Omitting five repeated baselines saved 890
input bytes. The explicit version and exit wrapper added 192 output bytes.
Inner results were identical. The transport is local binary stdin and
JSON stdout. These byte totals do not measure context tokens.

The [VS Code command](../editors/vscode/README.md#reuse-one-private-verifier)
keeps the existing cold default. With `semaprax.proofReuse` enabled,
the test observed one process start for two requests. Separate profiles
showed identical displayed reports. Both preserved the unsaved edits and
the saved bytes and left empty scratch after closing. The test uses a
local development extension and generated trusted fixture. It does not
exercise Marketplace distribution or a remote workspace.

## Contract strength is an additional decision

For a function with `ensures result >= 0`, change a body returning zero to
one returning one. Both prove. The ordinary preview correctly sees an
unchanged contract. [Strength preview](../scripts/graph_review/STRENGTH_PREVIEW.md)
returns `review` with two different legal results for the same argument.
An intentional choice of several legal answers can be useful. This is why
the stricter decision is opt-in. The check cannot infer the task's intent.

A weakened postcondition that introduces a result remains a breaking change.
An implementation violating its guarantee remains refuted. Empty domains,
inputs with no permitted result, unsupported predicates and exhausted
budgets cannot establish uniqueness. [Focused tests](../scripts/graph_review/test_strength_preview.py)
exercise the distinction and exact replay of the full receipt. No new
compiler syntax, backend guarantee, machine-code proof or publication
authority follows from these review tools.

## Tracked changes

| OPT issue | Scope |
| --- | --- |
| [#1664](https://github.com/wavect/semaprax/issues/1664) | Keep one opt-in proof worker for repeated unsaved VS Code previews |
| [#1665](https://github.com/wavect/semaprax/issues/1665) | Reuse proved function rows with exact dependency and tool binding |
| [#1666](https://github.com/wavect/semaprax/issues/1666) | Invalidate idle proof workers on document and authority changes |
| [#1667](https://github.com/wavect/semaprax/issues/1667) | Test the persistent editor transport against hostile and delayed replies |
| [#1668](https://github.com/wavect/semaprax/issues/1668) | Eliminate duplicate body graph compilation in incremental previews |
| [#1669](https://github.com/wavect/semaprax/issues/1669) | Stress incremental proof invalidation across edits and refusals |
| [#1670](https://github.com/wavect/semaprax/issues/1670) | Bound and cancel the warm editor process tree |
| [#1671](https://github.com/wavect/semaprax/issues/1671) | Expose bounded proof sessions over private binary stdin |
| [#1672](https://github.com/wavect/semaprax/issues/1672) | Profile warm verification separately from input and tool checks |
| [#1673](https://github.com/wavect/semaprax/issues/1673) | Check repeated previews through the real VS Code extension host |
| [#1674](https://github.com/wavect/semaprax/issues/1674) | Fail closed on stale, truncated or oversized proof worker traffic |
| [#1675](https://github.com/wavect/semaprax/issues/1675) | Bind compact contract-strength feedback to replayable evidence |
| [#1676](https://github.com/wavect/semaprax/issues/1676) | Find underconstrained contracts even when the candidate proves |
| [#1677](https://github.com/wavect/semaprax/issues/1677) | Compare multi-function incremental verification with live Vera |
| [#1678](https://github.com/wavect/semaprax/issues/1678) | Measure end-to-end cold and warm proof worker costs |
| [#1679](https://github.com/wavect/semaprax/issues/1679) | Publish Vera incremental verification results and operating boundaries |
| [#1680](https://github.com/wavect/semaprax/issues/1680) | Reduce repeated field overhead in compact proof results |
| [#1681](https://github.com/wavect/semaprax/issues/1681) | Replay and count packed proof responses on the same edits |
