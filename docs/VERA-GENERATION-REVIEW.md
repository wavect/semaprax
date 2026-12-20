# Vera XII · What can an agent learn from sixteen executions?

Status: Comparative review.

Audience: compiler and agent tooling contributors.

In sixteen executions, SEMAPRAX exercised 96 distinct pairs of small
integers across four arguments. Vera exercised 51 in its first sixteen,
then reached 102 by running 33 tests. The result depends on the values
chosen, which arguments can vary independently and what the budget counts.
The [raw results and commands](../benchmarks/cross-language-v1/vera/README.md#trial-generation-and-review-reuse)
let a reviewer change those assumptions.

We checked [Vera main](https://github.com/aallan/vera/tree/8002da37a1d07531b062e543ecf0e3c5e472f6ae),
[release 0.2.11](https://github.com/aallan/vera/releases/tag/v0.2.11),
92 open issues and eight PR titles from the most recent 100 open entries.
The revision and release match the [previous study](VERA-COVERAGE-REVIEW.md).
We followed these upstream threads into the implementation.

| Signal | Question tested here |
| --- | --- |
| [Generated failure reproduction #1932](https://github.com/aallan/vera/issues/1932) and [input synthesis #440](https://github.com/aallan/vera/issues/440) | Which actual inputs did each tool execute and what did they cover? The present experiments use integers. ADT synthesis is outside this comparison. |
| [Mutation selection #1941](https://github.com/aallan/vera/issues/1941), [interrupted sweep #2064](https://github.com/aallan/vera/issues/2064) and [contract strength #2062](https://github.com/aallan/vera/issues/2062) | Can a small set of real inputs distinguish multiple changed bodies? Can the report distinguish a skipped check from a negative result? |
| [Parse reuse PR #2066](https://github.com/aallan/vera/pull/2066), [worker PR #2057](https://github.com/aallan/vera/pull/2057) and [self-rewrites #1893](https://github.com/aallan/vera/issues/1893) | What work can the reviewer remove without reusing evidence supplied by the editor? |

## Test generation and the execution budget

The previous two-Boolean examples exhausted the domain in four and two
tests. Four signed integers expose a different problem. Vera's released
[generator](https://github.com/aallan/vera/blob/v0.2.11/vera/tester.py#L2193-L2228)
first [pins one argument at a time](https://github.com/aallan/vera/blob/v0.2.11/vera/tester.py#L2273-L2295)
and obtains a full model for the others. It deduplicates vectors and
searches for more models while the count is below the request. Seeding
can already exceed the request. The [nine seeds](https://github.com/aallan/vera/blob/v0.2.11/vera/tester.py#L199-L216)
are 0, ±1, ±2, ±10 and ±100. The [integer generator bounds](https://github.com/aallan/vera/blob/v0.2.11/vera/tester.py#L2008-L2014)
are ±2⁵³. These are generator choices. They do not define the language's
integer semantics.

We ran the distributed Wasm test engine with distrust enabled and 16
requested trials. The observation wrapper calls the original runner,
preserves input order and reconciles every pass with the CLI totals.
The functions take four integers, always return zero and promise zero.
The second fixture requires the first two arguments to match. We check
that constraint on every observed vector, accounting for Vera's reverse
slot numbering. SEMAPRAX runs the checked interpreter. Counts below
cover only the target function. The ordinary and packed SEMAPRAX reports
also include a separate zero-argument entry point.

The [integer run](../benchmarks/cross-language-v1/vera/generation-integer.json)
showed that packing endpoints still missed many combinations of Vera's
small values. We added an explicit [integer palette](../scripts/graph_review/PALETTE_TRIALS.md)
and [repeated the experiment](../benchmarks/cross-language-v1/vera/generation-palette.json)
using Vera's ordered seed list. Both captures replayed byte for byte.
Every Vera vector matched across the two experiments.

### Count distinct joint assignments

A pair is two argument positions and the two values they received in
the same execution. Repeated occurrences count once. The endpoint set
contains the signed minimum, −1, 0, 1 and signed maximum. The shared set
contains −1, 0 and 1. The first-16 rows are measured prefixes of the
actual Vera runs. All executions passed and every vector in each run
was distinct.

| Domain | Generator | Runs scored | Endpoint pairs | Shared pairs | Vera seed pairs |
| --- | --- | ---: | ---: | ---: | ---: |
| Independent | Vera prefix | 16 | 16 | 16 | 51 |
| Independent | Vera complete | 33 | 18 | 18 | 102 |
| Independent | SEMAPRAX ordinary | 16 | 51 | 30 | 30 |
| Independent | SEMAPRAX packed | 16 | 96 | 36 | 36 |
| Independent | SEMAPRAX palette | 16 | 19 | 19 | 96 |
| Independent | Feasible totals | | 150 | 54 | 486 |
| First two equal | Vera prefix | 16 | 18 | 18 | 67 |
| First two equal | Vera complete | 25 | 18 | 18 | 94 |
| First two equal | SEMAPRAX ordinary | 16 | 56 | 28 | 28 |
| First two equal | SEMAPRAX packed | 16 | 85 | 33 | 33 |
| First two equal | SEMAPRAX palette | 16 | 18 | 18 | 89 |
| First two equal | Feasible totals | | 130 | 48 | 414 |

Four positions yield six position pairs. With `n` values, independent
inputs permit `6n²` assignments. Constraining the first pair to equality
reduces this to `5n² + n`. Sixteen inputs can therefore hit at most 96
independent pairs. With equality and five values the ceiling is 85,
and with nine it is 89. Both specialized schedules reached their
respective ceilings. Neither covers all feasible pairs. Vera's complete
runs reached more small-value pairs, and the best choice for endpoint
coverage differs from the best choice for application values.

### Count the work behind the samples

The [ordinary strategy](../scripts/graph_review/PAIR_TRIALS.md) requests
a model per boundary target until it exhausts a limit. The packed strategy
screens the 625 possible boundary vectors against ordered preconditions
and greedily picks vectors with the greatest number of fresh hits.
A deterministic column schedule breaks ties. Any remaining budget can
fund solver queries for missing targets, including interior witnesses.
The palette planner uses a bounded quadratic schedule with variants for
equal columns. It screened 479 distinct candidates out of 6,561 possible
vectors. Of those, 479 passed the unrestricted guard and 109 passed
the equality guard.

| Target work | Independent | First two equal |
| --- | ---: | ---: |
| Ordinary solver queries | 20 | 50 |
| Packed solver queries | 0 | 0 |
| Ordinary domain, single and joint hits out of 171 | 71 | 77 |
| Packed domain, single and joint hits out of 171 | 117 | 106 |
| Ordinary solver-proven unreachable | 0 | 20 |
| Packed solver-proven unreachable | 0 | 0 |

Zero solver queries still entails concrete screening, evaluation of
symbolic expressions and replay. In the equality case the packed trial
leaves 65 targets open. The fixture lets us calculate that 20 of these
are impossible. The general-purpose command reports all 65 as open
because it spent the witness budget without proving those exclusions.
Use ordinary mode when exclusions are more important than hit count.

## Preserve gaps at a lower response cost

The [coverage map](../scripts/graph_review/TRIAL_MAP.md) uses one digit per
target with the query result and a hit bit. This keeps incidental coverage
visible when a different witness covers an unattempted or unknown target.
The comparison decoded all four maps, checked every target against the full
receipt and recovered the counts and gaps in the compact projection.
The full receipt carries the actual arguments and runtime outcomes.

| Input and strategy | Full bytes | Compact bytes | Map bytes | Full tokens | Compact tokens | Map tokens |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Independent ordinary | 19,238 | 8,711 | 436 | 7,123 / 7,184 | 2,941 / 2,942 | 151 / 150 |
| Independent packed | 23,227 | 1,705 | 434 | 8,418 / 8,481 | 587 / 593 | 151 / 153 |
| Equal ordinary | 19,454 | 6,524 | 436 | 7,199 / 7,257 | 2,203 / 2,205 | 149 / 149 |
| Equal packed | 23,174 | 1,916 | 434 | 8,414 / 8,479 | 665 / 669 | 152 / 152 |

Token columns give `cl100k_base` then `o200k_base` for serialized replies.
The full packed report costs more than the ordinary one. The map is
appropriate for choosing the next test. Keep full evidence for debugging.
These figures exclude the request, instructions and source.

## Which tests distinguish a rewrite?

[Mutation selection](../scripts/graph_review/MUTANT_SUITE.md) seeks a safe
disagreement between the baseline and each checked candidate. It pins the
model, replays the baseline and candidates and searches all subsets of the
small observed input pool. A changed return or a reproduced postcondition
failure distinguishes a candidate. Skipped cells, rejected interfaces,
unknown solver outcomes and inconclusive executions remain visible.

The [live controls](../scripts/graph_review/test_mutant_suite.py) use
`f(x) = x`. When only 1 is admitted, one input distinguishes both constant
0 and constant 2. When 0 and 1 are admitted, constant 0 requires the
input 1 and constant 1 requires the input 0. Constant 2 differs on both.
The selected two-input suite covered all three candidates after six solver
checks and eight interpreter executions. Minimality applies to the recorded
matrix. Solver failure to find a difference does not establish a general
equivalence theorem.

## Fixed-contract review latency

The [reuse run](../benchmarks/cross-language-v1/vera/generation-reuse.json)
uses the previous four weak-contract proposals. A private 32 MiB inventory
retains exact graph bytes for the baseline and distinct alternatives.
The reviewer checks every graph against the proof, source and compiler.
The [verification path](../scripts/graph_review/BEHAVIOR_BATCH.md) still
regenerates the pairs independently. No saved graph is accepted as input.

| Mode | Seconds including setup | Compiler processes | Graph calls | Executable hashes | Body proofs |
| --- | --- | ---: | ---: | ---: | ---: |
| Ordinary | 6.886, 9.316 | 10 | 8 | 14 | 5 |
| Reuse | 4.389, 4.621 | 6 | 4 | 10 | 5 |
| Reuse and grouping | 2.328, 2.958 | 4 | 2 | 8 | 5 |

Mean end-to-end time fell from 8.101 to 4.505 seconds with reuse and
2.643 seconds with both options, reductions of 44.4% and 67.4%. Every
mode reproduced the same full report and decisions. Timing and work
counts were collected separately. Two samples per mode do not characterize
tail latency. This comparison measures a SEMAPRAX optimization. The
previous Vera editor trial has a different scope and timing boundary.

## Verification boundary

The full integrated Rust build stopped under macOS memory pressure.
The review timing uses the [rebuilt isolated graph harness](../benchmarks/cross-language-v1/vera/coverage-rebuilt-isolation.json)
and its previously built interpreter. The input generation and mutation
runs use the previous CLI directly. This batch changes Python review
tools and benchmark drivers. The measurements establish local behavior on
the pinned binaries. They do not verify a freshly linked compiler, machine
code correctness, branch coverage or performance on other applications.

## Implementation record

| OPT issue | Work |
| --- | --- |
| [#1748](https://github.com/wavect/semaprax/issues/1748) | Keep checked graphs inside one bounded optimization review |
| [#1749](https://github.com/wavect/semaprax/issues/1749) | Reuse checked graphs for fixed-contract body comparisons |
| [#1750](https://github.com/wavect/semaprax/issues/1750) | Combine grouped graph acquisition with independent cold replay |
| [#1751](https://github.com/wavect/semaprax/issues/1751) | Measure compiler calls and hashes saved by behavior review reuse |
| [#1752](https://github.com/wavect/semaprax/issues/1752) | Pack four-argument boundary pairs into a fixed witness budget |
| [#1753](https://github.com/wavect/semaprax/issues/1753) | Recover constrained pair coverage without inventing unreachable targets |
| [#1754](https://github.com/wavect/semaprax/issues/1754) | Expose actual packed hits, remaining gaps and replayable trial evidence |
| [#1755](https://github.com/wavect/semaprax/issues/1755) | Measure packed versus ordinary coverage on the live interpreter |
| [#1756](https://github.com/wavect/semaprax/issues/1756) | Generate separating inputs for candidate bodies that survive fixed tests |
| [#1757](https://github.com/wavect/semaprax/issues/1757) | Schedule bounded comparison work across all proposed mutants |
| [#1758](https://github.com/wavect/semaprax/issues/1758) | Compute exact minimum distinguishing suites over a replayed input pool |
| [#1759](https://github.com/wavect/semaprax/issues/1759) | Bind mutation-suite selection to independent source and tool replay |
| [#1760](https://github.com/wavect/semaprax/issues/1760) | Encode exact pairwise coverage and solver states in a bounded bitmap |
| [#1761](https://github.com/wavect/semaprax/issues/1761) | Verify coverage summaries by regenerating the underlying trials |
| [#1762](https://github.com/wavect/semaprax/issues/1762) | Observe actual Vera i64 Wasm test inputs under a fixed trial limit |
| [#1763](https://github.com/wavect/semaprax/issues/1763) | Compare three generators on one independent boundary inventory |
| [#1764](https://github.com/wavect/semaprax/issues/1764) | Price reconstructable coverage against full and compact trial reports |
| [#1765](https://github.com/wavect/semaprax/issues/1765) | Publish Vera XII results, build boundaries and repeatable commands |
| [#1766](https://github.com/wavect/semaprax/issues/1766) | Rescore generated vectors on Vera’s own integer seeds and the common subset |
| [#1767](https://github.com/wavect/semaprax/issues/1767) | Support caller-selected integer test values without a Cartesian explosion |
| [#1768](https://github.com/wavect/semaprax/issues/1768) | Replay a bounded application-specific integer suite with explicit gaps |
| [#1769](https://github.com/wavect/semaprax/issues/1769) | Retest the observed Vera seed advantage with equal input values |
