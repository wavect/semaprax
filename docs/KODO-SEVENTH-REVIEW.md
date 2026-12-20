# Kōdo review 7 | Matched native programs and affected tests

Status: Comparative review.

Audience: compiler and developer tooling contributors.

[Upstream snapshot](https://github.com/rfunix/kodo/tree/a39961b478b0b7999ef19307e6844f2fc1f9c81a) · [Earlier review](KODO-SIXTH-REVIEW.md) · [Draft PR](https://github.com/wavect/semaprax/pull/1022)

Two findings changed this branch. First, the name of a modified helper was
a poor way to find the test that depended on it. Second, one of the ten
scalar solutions produced a wrong value on a common positive input even
though the executable exited successfully. Both observations show why an
agent needs the selected inventory and actual outputs before reporting a pass.

The upstream revision remained `a39961b`. The open issues concerned
[agent skills](https://github.com/rfunix/kodo/issues/57),
[intent plugins](https://github.com/rfunix/kodo/issues/41) and
[agent communication](https://github.com/rfunix/kodo/issues/35).
There were no open PRs at inspection. We focused on repeatable, local
checks that one agent can hand to another without granting new capabilities.

## What changed when the helper changed

Kōdo's [test filter](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodoc/src/commands/test.rs#L487-L543)
matches a substring of the test name. In the [live experiment](../benchmarks/cross-language-v1/kodo/impact_comparison/README.md)
we changed `increment(x)` from `x + 1` to `x + 2`. Filtering on `increment`
ran zero tests. Filtering on `checks arithmetic` caught the wrong answer,
as did running both tests. The pinned invocation returned exit 0 in all
four modes, including the empty string filter. We checked the transcript
and the actual values 3 and 2. This observation is specific to the tested
toolchain and invocation.

SEMAPRAX now compares two freshly checked graphs and an explicit inventory
of persistent roots. Each changed function starts an independent reverse
walk in each revision. This preserves removed paths without ever joining
edges from different revisions. A next-hop map gives one shortest witness
without repeating a long chain for every caller. Non-function changes
conservatively select the entire inventory. The report explains selection
separately from execution. The caller must supply the inventory.

In the same example, the [live receipt](../benchmarks/cross-language-v1/kodo/impact_comparison/local.json)
selected `demo.check_arithmetic` and left `demo.smoke` unselected. The
full selection report took 1,474 bytes and the brief took 1,138. The
[opt-in runner](../scripts/graph_review/IMPACT.md) regenerated the report
and executed the selected assertion. The checked interpreter failed its
postcondition with exit 3 from the runner. Empty selection exits 4.
The runner accepts up to 16 selected roots with zero arguments and checked
postconditions in a pure scalar call tree. It cannot certify coverage of
undiscovered tests, replace general test discovery or authorize gate changes.
OPT #1211–1213 and #1222–1223.

## Source cost and observed outputs

[Reproduction](../benchmarks/cross-language-v1/kodo/scalar_alternatives/README.md) · [Complete evidence](../benchmarks/cross-language-v1/kodo/scalar_alternatives/local-report.json)

Both native toolchains built 80 independently executable programs each.
Each task has four matched inputs. Each count includes the full file,
including declarations, contracts, entrypoint and output driver. The
drivers request a scalar value, or length for bubble sort and merge.
Separate sequence checks cover 66 length and element observations. Counts
use tiktoken 0.12.0. No packet compression or shared prompt is assumed.

| Task | Kōdo cl100k | SEMAPRAX cl100k | Kōdo o200k | SEMAPRAX o200k |
| --- | ---: | ---: | ---: | ---: |
| v001 Absolute value | 440 | 358 | 436 | 358 |
| v002 Clamp | 547 | 404 | 543 | 404 |
| v003 Maximum of two | 456 | 316 | 452 | 316 |
| v004 Bounded addition | 482 | 410 | 478 | 410 |
| v005 Safe division | 410 | 388 | 410 | 388 |
| v006 Factorial | 496 | 448 | 492 | 448 |
| v007 Fibonacci | 560 | 524 | 548 | 524 |
| v008 GCD | 656 | 488 | 652 | 488 |
| v009 Power | 528 | 516 | 520 | 516 |
| v010 Integer square root | 726 | 590 | 722 | 590 |
| v011 Sum | 607 | 586 | 607 | 586 |
| v012 Minimum | 783 | 658 | 783 | 658 |
| v013 Maximum | 783 | 658 | 783 | 658 |
| v014 Linear search | 720 | 647 | 716 | 647 |
| v015 Count positive | 643 | 593 | 639 | 593 |
| v016 Running maximum | 450 | 312 | 446 | 312 |
| v017 Safe indexing | 690 | 493 | 689 | 493 |
| v018 Binary search | 996 | 853 | 992 | 853 |
| v019 Bubble sort | 1,039 | 1,003 | 1,035 | 1,003 |
| v020 Merge | 1,382 | 1,162 | 1,382 | 1,162 |
| **All 80 pairs** | 13,394 | 11,407 | 13,325 | 11,407 |

SEMAPRAX used 14.8% fewer cl100k tokens, 14.4% fewer o200k tokens and
32.2% fewer source bytes. Its four-program total was lower on each task
with both vocabularies. The smallest margin was four o200k tokens on
power. Small changes in style can matter at this scale. Kōdo includes
module metadata. SEMAPRAX includes persistent IDs and, on some tasks,
additional guards. These independently written ports also differ in
algorithm, such as [recursive Fibonacci](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/bench/vericoding/solutions/v007.ko#L7-L17)
and [iterative Fibonacci](../benchmarks/cross-language-v1/kodo/v007.spx).
The inputs bound the recursive version to 10. Several earlier reviews
informed fixture tuning, which limits the comparison to a known corpus.

- **78 pairs** returned exactly the same integer.
- **Binary search** found different valid positions in `[1, 1, 1]`.
  Kōdo returned 1 and SEMAPRAX returned the first position, 0.
- **Integer square root** returned 1,033 in Kōdo for 1,000,000. The
  mathematical floor is 1,000. Both SEMAPRAX native and interpreter
  returned 1,000. The [pinned solution](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/bench/vericoding/solutions/v010.ko#L7-L23)
  stops at ten iterations and promises a nonnegative result. The wrong
  floor satisfies that weaker postcondition. This is a fixture defect,
  with no inference about the correctness of Kōdo's compiler.

The comparison independently reconstructed both languages' drivers and
checked output hashes, source hashes and costs, input ordering, toolchain
identity, valid duplicate positions and the upstream ten-step arithmetic.
The results support claims about these programs on one machine. They do
not measure model success rates, wall-clock speed or native compiler
correctness for arbitrary programs. OPT #1220–1221.

## A shorter square-root implementation

The [alternative](../benchmarks/cross-language-v1/kodo/scalar_alternatives/v010.spx) eliminates the ten
unconditional warmup iterations from our earlier port and checks convergence
immediately. It retains the full floor postcondition. The source falls from
183 to 147 tokens on each vocabulary. Across 18 square-root inputs the
integer model counts 187 iterations instead of 274. This is an algorithm
step count. The [boundary run](../benchmarks/cross-language-v1/kodo/scalar_alternatives/local-boundaries.json)
checked 46 successes and 16 rejected inputs on the interpreter, native and
Core Wasm independently. It covers square neighbors, signed division,
arithmetic limits and explicit precondition failures. It does not execute
out-of-domain upstream arithmetic. OPT #1218–1219.

## Unsaved diagnostics and navigation

Kōdo [checks open text](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodo_lsp/src/lib.rs#L153-L181)
and has [cursor definition support](https://github.com/rfunix/kodo/blob/a39961b478b0b7999ef19307e6844f2fc1f9c81a/crates/kodo_lsp/src/lib.rs#L184-L203).
SEMAPRAX now exposes [digest-bound diagnostics](CANONICAL-COMMENTS-V1.md#unsaved-standalone-editor-buffers)
with exact UTF-8 byte spans. VS Code maps them to UTF-16 in the captured
document. Set `semaprax.checkWhileEditing` to `true` in user settings
to enable transient diagnostics. It defaults off independently of saved
checks. Edits supersede old jobs, and the live checker runs one compiler
child at a time.

Unsaved standalone buffers support stable-ID navigation and lenses for
identity, effects and contract counts. Simultaneous lens requests for one
snapshot share an in-flight query. Editing during the picker cancels the
reveal. Project overlays and general call-site definition lookup remain
outside this operation. OPT #1214–1217 and #1224.

Verification was local and focused. The full quality gate was excluded.
