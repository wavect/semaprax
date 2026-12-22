# Cross-project follow-up III

Status: Follow-up study of selected workloads.

Audience: Compiler contributors and benchmark maintainers.

The [previous review](COMPARISON-SECOND-FOLLOW-UP.md) left expensive
finite checks, single-input mutation trials and a gap in wide policy review.
This follow-up also tests two Thera cases in the editor and native backend.
The results below come from one Apple silicon Mac. All timing comparisons
use SEMAPRAX on both sides. No upstream compiler was timed in this batch.

## Vera and Intent boundary testing · #2660 and #2661

The [resident campaign](../scripts/graph_review/PAIR_CAMPAIGN.md#run-a-grid-with-one-compiler-process)
checked 625 integer vectors, eight Boolean triples and one entry call.
In all three runs the only failure was the promised zero result for
`flags(false, true, true)`. Each run generated the same full report
byte for byte, including the interpreter digests. The compact reports
also matched.

| Execution order | Elapsed seconds |
| --- | ---: |
| Fresh resident process | 6.076 |
| One process per graph or call | 193.602 |
| Another fresh resident process | 2.979 |

The [measurements](../benchmarks/cross-language-v1/vera/resident-grid.json)
include graph checking, screening, execution, validation and serialization.
The [driver](../benchmarks/cross-language-v1/vera/resident_trial.py)
times these before counting tokens. The full report cost 152,596 bytes
and 56,623 cl100k tokens. The compact report cost 1,161 bytes and 345
tokens. For o200k the counts were 59,267 and 347. Keep the full receipt
for replay. The smaller response omits successful trial details.

Both modes used one identical private Unix comparison executable linked
against the existing SEMAPRAX development library. The resident runs
each used one graph request and 634 checked interpreter replies. The
variation between those runs and the single one-shot sample limit what
can be inferred about other hosts, builds or applications.

## Kōdo mutation review · #2656 and #2657

The [input matrix](../scripts/graph_review/MUTATION_MATRIX.md) selects
the smallest set of supplied inputs that reproduces every observed
postcondition kill. For example, two mutations in opposite branches
needed both inputs in the [live test](../scripts/graph_review/test_mutation_matrix.py).
A third admitted mutant survived. Separate cases distinguish a root
assertion failure from a callee failure, an invalid candidate and an
unattempted invocation. A replay recomputed the full result before
returning a compact selection. No conclusion extends to untested inputs.

## AILANG policy regressions · #2662 and #2663

A permission added to an unused route can matter to the next revision.
The [wide comparison](../scripts/graph_review/LINKED-WIDE.md#compare-two-revisions)
therefore records allowance changes separately from observed flow changes.
The [17-field tests](../scripts/graph_review/test_linked_wide_delta.py)
move a dependency between fields 16 and 1 across a partition boundary.
They also detect one new forbidden route, a dropped label, a newly
optional visit and one unused grant counted once across both partitions.
Both source snapshots and both policy files participate in replay.

## Thera editor startup · #2658 and #2659

With `--project-session`, the additional opt-in flag `--project-prewarm`
starts the project process during initialization. Authorization, request
limits, drift checks and teardown still apply. The
[paired runner](../benchmarks/cross-language-v1/thera/project_prewarm.py)
alternated the order of the two modes over six pairs per query and
required equal lookup responses throughout. First-response times
include startup. Warm entries are the median of six per-session medians
over 16 subsequent requests each. All entries are milliseconds.

| Request | First, default | First, prewarmed | Warm, default | Warm, prewarmed |
| --- | ---: | ---: | ---: | ---: |
| Closed-file symbol | 202.43 | 174.15 | 4.14 | 3.92 |
| Open-file symbol | 198.21 | 178.80 | 3.08 | 3.88 |
| References | 203.07 | 187.52 | 4.31 | 4.89 |

In these [samples](../benchmarks/cross-language-v1/thera/project-prewarm.json),
first responses improved across all three workloads. Two warm medians
were slower. The default still starts a worker on demand.

## Thera guarded division · #2654 and #2655

The [linked validator](../proofs/darwin-guarded/README.md) checks one
production-generated helper in a private Darwin arm64 wrapper against
the [guarded expression](../benchmarks/cross-language-v1/thera/cases/guarded.spx).
It models signed 64-bit operands and a 32-bit entry depth. The depth
check runs first. With an admitted depth, a zero divisor bypasses division,
minimum divided by negative one returns arithmetic status 5, and all
other pairs return the truth value of the quotient exceeding three.
The checker covers 93 instruction positions across five cases and checks
depth restoration and output publication under the stated runtime assumptions.

The [replayed receipt](../proofs/darwin-guarded/receipt.json) includes
121 interpreter/native pairs and 12 extra native depth probes.
Inverting the guard reached division by zero for (4, 0). Changing the
threshold from three to four gave the wrong value for (4, 1). The checker
requires the corresponding semantic error for each mutated image.

[General production correctness](https://github.com/wavect/semaprax/issues/2528)
remains open. A validated wrapper cannot establish correctness for all
programs or targets. [Aggregate match results](https://github.com/wavect/semaprax/issues/2541)
also remain open. The [v1 contract](RFC-0002-ALGEBRAIC-DATA.md) requires
the compiler to reject that form. Wider policy comparisons use only
admitted inputs.
