# Proving a nested countdown

Status: Comparison with a locally checked SEMAPRAX example.
Audience: Language and verification researchers.

30 December 2026 · [#3601](https://github.com/wavect/semaprax/issues/3601) and [#3602](https://github.com/wavect/semaprax/issues/3602)

A grid scanner starts at an arbitrary row and column. A step decrements
the column. At column zero it moves back one row and resets the column to
three. Can we prove that the scan terminates and preserves a Boolean mark
for every admitted grid, even when two functions take turns?

## Four approaches to recursion

The upstream links describe specific proof routes at the reviewed commits.
Only the SEMAPRAX verifier ran on the new example.

| Language | What the reviewed route checks | What to compare |
| --- | --- | --- |
| [Rattle](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/docs/GUIDE.md#L178-L183) | The author supplies a decreasing numeric measure in the AnTT proof files. | A possible mathematical measure here is four times the row plus the column. It can exceed signed 64-bit range. A proof must justify the arithmetic domain. |
| [Bend 2](https://github.com/bendlang/bend/blob/6dda2093ab084e21529e1906b3d0e55b8b5ebe50/guide/GUIDE.md#L87-L120) | Earlier arguments must remain unchanged up to the first structurally smaller argument. Later arguments can reset. Its guide excludes mutual recursion from this profile. | A pair of structural counters can express the order. The guide suggests combining mutually recursive functions and adding a selector. |
| [AILANG](https://github.com/sunholo-data/ailang/blob/1a5030e34d72cfc35f35e0324cf05e9b59d4b863/internal/smt/induction.go#L3-L40) | The induction engine recognizes list tails and integer countdowns and guards hypotheses by descent. This route excludes mutual recursion. | The [earlier comparison](AILANG-THIRTY-SIXTH-REVIEW.md) covered an older revision. A bounded expansion alone no longer describes the reviewed engine. |
| [SEMAPRAX](../scripts/graph_review/VERIFY-CONTRACTS.md#induction-over-variant-payloads) | The opt-in checker derives an ordered tuple from the active case's integer fields. It verifies every recursive edge and requires the entire group and its dependencies to pass. | One Copy variant carries both signed counters and the mark. The single-function and mutually recursive forms passed with no user-written measure. |

## Proof and failure controls

[Grid](../scripts/graph_review/variant-grid.spx) admits the empty case and all
pairs of nonnegative i64 values with either mark. Each selected call must
be safe and meet its callee's precondition. A step from (r, 0) to (r − 1, 3)
decreases the first coordinate despite increasing the second. Comparing
the tuple directly avoids computing a combined measure in machine arithmetic.

At `edfbbc13c` the checker returned incomplete for the multi-field rank.
After expanding the rank, the body check still exhausted its 100,000-unit
solver budget. [Constant-offset checks](../scripts/graph_review/BODY_PROOF.md)
settled that obligation with the original budget and one-second timeout.
The [equivalence tests](../scripts/graph_review/test_body_terms.py) compare
both the value and the overflow predicate with the old widened encoding
for every signed left operand at seven fixed right operands per operator.

[Regression cases](../scripts/graph_review/test_verify_contracts.py) check
two descent obligations in the single function and four in the mutually
recursive pair. A stalled inner step, an increasing outer counter and an
admitted negative coordinate each prevent proof. Subtracting two columns
instead of one produced a precondition failure at column one, confirmed by
the interpreter wrapper. Changing the reset invalidated the old receipt.

Run the [induction commands](../scripts/graph_review/VERIFY-CONTRACTS.md#induction-over-variant-payloads)
with `variant-grid.spx` and the pinned Z3 environment. The local run used
the verifier at `55845e8ee` and the cached macOS debug compiler at
`f3dd27c36` (SHA-256 `9e42ffeed496ce8291851722d920187dafa83d1de8011d0edf0440b9831e1084`).
The canonical graph contained both recursive call sites in the expected
arms. The entry returned 1. Three fresh-process pairs generated identical
5,204-byte receipts and replayed them to 990-byte summaries. Generation
took 471.497, 460.092 and 460.668 ms. Replay took 459.284, 459.508 and
454.580 ms. Order alternated, starting with generation. Replay recomputes
the proof. Its benefit here is smaller output.

This is local analysis of checked source under the solver and graph
assumptions. It grants no authority, removes no runtime checks and proves
neither physical stack capacity nor preservation by a machine-code backend.

## Calls inside bitwise expressions

The [scalar checker](../scripts/graph_review/VERIFY-CONTRACTS.md#scalar-word-helpers)
now proves a recursive countdown with a call inside OR and AND
([#3618](https://github.com/wavect/semaprax/issues/3618)). Its postcondition
covers every nonnegative signed 64-bit input. The recursive step must
decrease even when its caller masks the result. A stalled step remained
incomplete. An overflowing base case under a zero mask was refuted at
zero and confirmed by interpreter trace. Ten focused checks passed with
the cached compiler.

[The follow-up](https://github.com/wavect/semaprax/issues/3619) also
checks a nonconstant summary. For nonnegative `n` and `x`, the recursive
helper returns the low byte of `x` after counting down `n`. Its caller
proved that `mask(3, 123)` returns 123. A seven-bit summary still fits
that one call, but fails for other inputs. Checking the helper on its
own domain found the error and the interpreter confirmed it. The
[regression](../scripts/graph_review/test_verify_contracts.py) also
refused a stale receipt and a user call hidden in a precondition.

On 30 December the reviewed Rattle and Bend heads were unchanged.
[AILANG's induction implementation](https://github.com/sunholo-data/ailang/blob/c1435fa97966fb92292d15c245835cec15631cb9/internal/smt/induction.go)
had the same Git blob at its newer head. Two open proposals illustrate
different proof obligations. [Rattle #1659](https://github.com/anthropics/rattle/pull/1659)
models selected ARM64 instructions for Windows in AnTT.
[Bend #2397](https://github.com/bendlang/bend/pull/2397) addresses
preservation of the input array through a linear read. Neither proposal
was counted as shipped. The scalar countdown says nothing about either
property. No upstream compiler ran on the new countdown.

## From loop progress to a checked caller

The [earlier Rattle comparison](https://github.com/wavect/semaprax/issues/1015)
distinguished progress from a preserved invariant. On the [two-fold workload](BEND2-REVIEW.md#two-fixed-length-workers),
a decreasing counter establishes a step bound. Keeping the accumulator
in the word interval establishes arithmetic safety. Neither fact alone
establishes the caller's exact result.

The [contracted example](../scripts/graph_review/contracted-fold.spx)
states only the input and result ranges on the leaf. The caller asserts
the exact joined answer. The ordinary expansion engine at `50845d501`
left both functions incomplete on the original spelling `count = count - 1`.
The [affine call checker](../scripts/graph_review/VERIFY-CONTRACTS.md#bounded-affine-loops)
proved all seven obligations on both that spelling and the canonical
`count -= 1`. Its independent coefficient calculation covers all 2³²
admitted inputs even though the caller selects only 1 and 17.

On 30 December 2026 the canonical file produced a 5,141-byte full
receipt and a 292-byte verdict after exact replay. The respective
o200k_base counts were 2,237 and 99 (tiktoken 0.12.0). Both used the
cached debug compiler identified above. The verdict carries the digest
of the full report. Keep the report to replay it.

An invalid first call failed its precondition before entering the loop.
A false guarantee on a two-step loop failed in the interpreter.
A false claim about the full-length caller exhausted the concrete replay
budget and stayed incomplete. The [tests](../scripts/graph_review/test_fold_contracts.py)
also exercise a non-power-of-two reduction whose intermediate summary
product exceeds unsigned 64 bits. These results concern SEMAPRAX's checker
only. No competing verifier was timed on this example.

## What the performance results establish

The following measurements came from separate experiments. They do not
time the new proof, and the workloads cannot be aggregated into a ranking.

| Opponent and workload | SEMAPRAX result | Remaining gap |
| --- | --- | --- |
| [Rattle, nine small Linux expression programs](RATTLE-SIXTEENTH-REVIEW.md#executed-comparison) | The specialized target used 2,452 combined ELF bytes against 3,545. | It won 40 of 81 timing comparisons. Rattle ran with `--unproved`. Neither the general native backend nor proof-checking speed inherits the size result. |
| [Bend, 12 million arithmetic steps](BEND2-REVIEW.md#which-changes-helped-the-loop) | With a reachable but untaken parallel branch, 13.697 ms against 48.706 ms. | The plain loop lost at 13.715 ms against 10.992 ms. The experiment used an explicit low-word mask. [Actual splits](BEND2-REVIEW.md#standalone-pair-entry-29-december-2026) had overlapping ranges. |
| [Bend, one-step word inputs on arm64](BEND2-REVIEW.md#two-scoped-iterations-on-unchanged-input) | The native emitter reproduced both measured C files exactly. The plain loop took 7.023 ms against 12.189 ms and the reachable but untaken fork took 7.016 ms against 55.753 ms. | The word primitive and scoped loop differ from the earlier explicit mask. Neither timed path spawned a worker. |
| [Bend, same folds after specialization](BEND2-REVIEW.md#specializing-the-same-two-folds) | SEMAPRAX computed the same results in 2.882 ms serial and 3.201 ms parallel versus 22.498 and 13.547 ms for Bend. | The emitter eliminated the iterations for these seeds. No general scheduler comparison follows. |
| [Bend, two active 12-million-step folds](BEND2-REVIEW.md#two-fixed-length-workers) | The fork reduced the SEMAPRAX median from 40.514 to 23.467 ms. The two worker intervals overlapped on distinct threads in the untimed probe. | Bend was faster at 22.358 ms serial and 13.009 ms parallel. The two languages use different arithmetic representations. |
| [AILANG v1.1.0, shared accepted checks](AILANG-SEVENTH-REVIEW.md#time-to-a-usable-result) | Cold verdicts took 14.963 ms median against 26.303 ms. | A full SEMAPRAX batch of one took 347.426 ms. The tools used different reply formats, input routes and build profiles. |

The old AILANG comparison excluded three rejected conjunctions. Replaying
the exact [depth inputs](../benchmarks/cross-language-v1/ailang/nesting/measure.py)
at 128, 129 and 160 with the cached SEMAPRAX compiler above produced
verified footers for all three. The source digests matched the [original
receipt](../benchmarks/cross-language-v1/ailang/nesting/local.json).
This updates the acceptance result alone. The older timings are unchanged.
