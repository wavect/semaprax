# When a contract edit hides a failure

Status: Rattle review for the cases described below.

Audience: Compiler contributors and benchmark maintainers.

21 December 2026 · [Previous review](RATTLE-TWENTY-FOURTH-REVIEW.md) · [Run the comparison](../scripts/verification_audit/BOUNDARY-DELTA.md)

[Rattle main](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56)
remained on the initial release. The search returned 214 open pull requests
and 267 open issues. This round examined eleven proposed patches, including
the ones below. Their examples are evidence about the proposals. None of
the changes below assumes Anthropic merged them.

## Test the claim that a bug is fixed

[Rattle PR #388](https://github.com/anthropics/rattle/pull/388) shows
two ways to miss a case. The postcondition might admit a wrong answer,
or a precondition might remove the offending call. The distinction matters
for automated repair. When an agent edits both a body and its contract, a
green rerun may have changed the question. [Issue #262](https://github.com/anthropics/rattle/issues/262)
and [PR #313](https://github.com/anthropics/rattle/pull/313) also highlight
the caller's obligation to establish the callee's precondition. Narrowing
that precondition can break callers whose previous results were correct.

I reproduced this problem on the SEMAPRAX
[wide.edge fixture](../benchmarks/cross-language-v1/intent/wide.spx).
For inputs in 0 through 100 the postcondition requires the result to
equal `x`. Only the upper corner returns `x + 1`. I changed a single
requirement to `x <= 99` and left the function body alone.

| Run with a budget of 16 | What the reviewer learns |
| --- | --- |
| Original, independent | 23 of 24 interactions returned successfully. The postcondition failed at (100, 100). |
| Narrowed, independent | All 24 interactions returned successfully. No call had x = 100. |
| Original versus narrowed | 20 distinct inputs, each called on both revisions. One masked failure, three lost successful inputs and 16 unchanged returns. |
| Original versus body returning x | The original failure became a return. Both plans completed and the strict comparison accepted the repair. |

[OPT #2462](https://github.com/wavect/semaprax/issues/2462) preserves the
original question by replaying the union of both plans. Using only old
inputs could miss a newly exposed boundary. Using only planned pairs
could lose a guided counterexample between the boundaries. The test with
one planned row demonstrates the latter. The boundary planner selects
the upper corner while guided search reaches the lower one.

A comparison cannot infer an intended result from a permissive contract.
A weaker postcondition can still make an old failure return successfully.
Review the original and new specification together. The report distinguishes
changed successful results, failures, lost inputs and newly admitted inputs
so that a reviewer can check which changes were intended.

## Decide which observations deserve credit

[Rattle PR #340](https://github.com/anthropics/rattle/pull/340) proposes
a narrowing regression after inlining. [PR #1462](https://github.com/anthropics/rattle/pull/1462)
describes out-of-range integers in two readers without demonstrating a
false proof. [PR #1428](https://github.com/anthropics/rattle/pull/1428)
points out that a reference check can omit a whole library. These examples
suggest checking the value, the reader and the denominator separately.

- [OPT #2463](https://github.com/wavect/semaprax/issues/2463) checks the
  concrete return type and value encoding, arguments, status and failing
  frame. It verifies source bytes, UTF-16 coordinates and the indexed
  clause of a reachable owner. Since graph identity alone cannot establish
  a span, the interpreter must reproduce the exact failure receipt. A
  nested precondition failure counts as a runtime failure.
- [OPT #2464](https://github.com/wavect/semaprax/issues/2464) shares the
  [guided v1](PROPERTY-GUIDED-V1.md) reader between the backend matrix
  and boundary audits. It recomputes the product before residual guards,
  including zero and unsigned 128-bit overflow. It checks case accounting,
  completion, strict exit, witness domains and reduction limits. Sampling,
  filtering and a complete product have different implications.

## Avoid repeated work without changing the answer

[Rattle PR #304](https://github.com/anthropics/rattle/pull/304) identifies
a sort key that left ties dependent on insertion order.
[Issue #1487](https://github.com/anthropics/rattle/issues/1487) asks how
to share computation across updates. Two local algorithms had expensive
repeated work and observable tie rules.

- [OPT #2465](https://github.com/wavect/semaprax/issues/2465) keeps a
  priority queue for boundary interactions. Removing single values can
  only reduce scores. Refreshing stale leaders until the highest score is
  current therefore preserves the original winner, including the final
  tuple tie break. Tests compare ordered prefixes against the old search.
- [OPT #2466](https://github.com/wavect/semaprax/issues/2466) uses support
  counts to bound the number of assertions needed. If the earliest IDs
  attain the full target at the lower bound, no smaller or earlier solution
  exists. Otherwise unique support forces some choices. A branch can be
  discarded when all its remaining assertions together fall short.
  The tests include exhaustive three-root, three-clause incidence matrices.

## Small answers with reproducible evidence

[Rattle PR #296](https://github.com/anthropics/rattle/pull/296) describes
a mismatch between the key recorded and the one checked.
[PR #300](https://github.com/anthropics/rattle/pull/300) reports a benchmark
that could silently lose output. [PR #291](https://github.com/anthropics/rattle/pull/291)
shows a misspelled flag turning a check into a write. The usage proposals
[#1427](https://github.com/anthropics/rattle/pull/1427) and
[#287](https://github.com/anthropics/rattle/pull/287) emphasize keeping the
interface discoverable. The paired command derives help from its parser,
disallows abbreviated switches and writes only private scratch files and
the requested output stream.

[OPT #2467](https://github.com/wavect/semaprax/issues/2467) derives a brief
from the exact complete receipt. Verification regenerates that receipt
before projecting examples. Tests cover a single added byte, stale source,
tool drift, supplying a brief as evidence and budgets on either side of
every example boundary, including the change from ten omissions to nine.

## Measurements and reproduction

The [local harness](../benchmarks/cross-language-v1/rattle/boundary_updates.py)
runs the paired audit twice and requires identical full bytes. The
2,048-byte view included all four changed calls with their arguments
and outcomes, including the failing clause identities. It omitted no
changed example. Stable returns still contribute to the count.

| View | Bytes including LF | Pinned o200k_base tokens |
| --- | ---: | ---: |
| Full | 29,263 | 10,547 |
| Brief | 1,582 | 468 |

The brief saved 95.6% of response tokens here. Tool and compiler digests
can change the exact count. This saves review context, while verification
still executes the entire bounded comparison.

The planner timings below are medians of seven local calls in microseconds,
alternating order. Reference functions reproduce the searches from
[the parent revision](https://github.com/wavect/semaprax/tree/60cb0b11469278c708aa41098aa39851e269807e/scripts/verification_audit).
Every timed result had to equal the reference. These measurements exclude
compiler startup, interpreter work and serialization.

| Planner fixture | Reference µs | Updated µs |
| --- | ---: | ---: |
| Eight 0–100 axes with medians, 740 obligations, limit 256 | 12,179.21 | 4,698.79 |
| Sixteen unique clauses, one root each | 27,120.58 | 4.58 |
| Sixteen identical roots, threshold eight | 28,463.88 | 16.00 |
| Eight overlapping pairs, first eight IDs cover all | 4,414.12 | 3.71 |
| Four adjacent pairs then eight unique roots | 8,904.50 | 52.42 |

The first three cover fixtures attain the lower bound with the earliest
IDs. The mixed fixture forces eight roots and still has choices among
the other eight. In an earlier run the overlapping case slowed from
4,445 to 4,746 µs. That prompted the additional lower bound on total hits.
The search remains exponential in general and capped at sixteen roots.

Run with a trusted compiler, a private scratch directory on the same host
and the benchmark's pinned tokenizer installed and cached locally.

```sh
python3 -I -B benchmarks/cross-language-v1/rattle/boundary_updates.py \
  --compiler "$SPX" --scratch "$SCRATCH"
```

The focused checks covered 54 tests across paired review, both evidence
readers, planning, boundary pairs, backend matrix, assertion suite and
portable suite. The live checks used a local debug compiler. In line with
[Rattle issue #1468](https://github.com/anthropics/rattle/issues/1468), the
scope is explicit. These are SEMAPRAX measurements only. This work supplies
neither a Rattle execution comparison nor a production machine-code proof.
