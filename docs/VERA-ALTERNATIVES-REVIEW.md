# Vera X · Which proposed change should an agent keep?

Status: Comparative review.

Audience: verification and contract tooling contributors.

When two requirements contradict each other, deleting either can restore
an input. In the example `x != 0`, `x == 0` with body `1 / x`, only one of
those changes lets the function run safely. On eight concrete relaxations
of three contradictory contracts, **four** restored a feasible domain but
failed the body or postcondition. Both verifiers caught those four failures
when given the changed sources.

The [previous comparison](VERA-DIAGNOSTIC-REVIEW.md) identified one conflict
at a time. This study asks which other conflicts remain, what weakening
would expose, and how much it costs to compare a group of alternatives.

## Scope of the upstream review

The [upstream main revision](https://github.com/aallan/vera/tree/8002da37a1d07531b062e543ecf0e3c5e472f6ae)
and [released 0.2.11 package](https://github.com/aallan/vera/releases/tag/v0.2.11)
were unchanged. We screened 100 open issue titles and eight open PR titles,
then followed the relevant reports into the released implementation.

- [Vera #1893](https://github.com/aallan/vera/issues/1893) describes how an
  automated rewrite can optimize for a weak validator. A successful candidate
  check can coexist with a weaker promise. The experiment keeps the old
  contract as an independent comparison point.
- [The speculative edit handler](https://github.com/aallan/vera/blob/v0.2.11/vera/lsp/extensions.py#L242-L289)
  normalizes document text and the URI, verifies a candidate and computes a
  change in obligations. [VerificationSession](https://github.com/aallan/vera/blob/v0.2.11/vera/obligations/session.py#L386-L423)
  can replay function results, including the state later checks depend on.
  [Worker scheduling](https://github.com/aallan/vera/pull/2057) and
  [library reuse](https://github.com/aallan/vera/pull/2066) address other
  sources of delay. Those proposed changes are outside the measured release.
- [Diagnostic attribution](https://github.com/aallan/vera/issues/1471),
  [checking proposed fixes](https://github.com/aallan/vera/issues/1992)
  and [integer overflow](https://github.com/aallan/vera/issues/1961) suggest
  three separate checks. Locate all conflicts, verify the proposed program,
  then test whether the reported failure can happen at runtime.

## From one contradiction to all minimal choices

The [conflict tool](../scripts/graph_review/CONFLICT_SETS.md) checks every
subset of up to eight scalar requirements, including the empty set. It
preserves the evaluation order of retained clauses. A subset may be unsafe
because a guard was removed. That differs from an empty input domain.
Solver uncertainty or budget exhaustion leaves no partial recommendations.

The tool returns inclusion-minimal conflicts and inclusion-minimal deletion
sets. Each deletion has a concrete input satisfying every remaining
requirement, and a projected body and postcondition verdict. A model for
one isolated conflict can still violate another requirement. This matters
when an agent intends to change the whole function.

| Original requirements in order | Minimal conflicts by index | Minimal deletions passing the projected proof | Minimal deletions failing it |
| --- | --- | --- | --- |
| `x != 42`, `x == 0`, `x != 0`, `y == 0`, `y != 0` | {1,2}, {3,4} | {2,3}, {2,4} | {1,3}, {1,4} |
| `x != 42`, `x >= 0`, `x < 0`, `x == 0` | {1,2}, {2,3} | {2} | {1,3} |
| `x != 0`, `x == 0` | {0,1} | {1} | {0} |

The first two functions return `x` and promise zero. The third divides one
by `x`. Vera emitted E538 for each original, pointing at `x != 42` in the
first two. Its [location policy](https://github.com/aallan/vera/blob/v0.2.11/vera/verifier.py#L6251-L6273)
selects a site for the combined contradiction. On the feasible control
`x != 42`, `x >= 0`, `x == 0` both tools found no contradiction.

The [independent oracle](../benchmarks/cross-language-v1/vera/conflict_trial.py)
partitions the integer line at 0 and 42, then checks all combinations of
representatives −1, 0, 1, 42 and 43. This covers all truth values of these
specific comparisons. It checks every subset, every deletion and every
witness independently of the solver. Each proposed deletion was then
materialized as private source in both languages. All eight fresh SEMAPRAX
body proofs agreed with the projection. Three failures violated the
postcondition and one divided by zero. The four refutations include
interpreter replay. See the [complete capture](../benchmarks/cross-language-v1/vera/alternatives-conflict.json).

A separate live test found that `x != 0` together with `x / x == 2` gave an
unknown solver result under the existing limits. The [scalar lowering](../scripts/graph_review/BODY_PROOF.md)
now gives structurally identical operands a quotient of one and a remainder
of zero on defined executions. It retains both operand evaluations and
divisor safety checks. The original solver limits now suffice. Removing the
first requirement leaves an unsafe division. Removing the second is the only
safe minimal choice.

These results describe a bounded local proof profile. Weakening a contract
changes what inputs a caller may supply. Neither a projected proof nor a
successful recompile establishes that the author intended the new promise.

## A counterexample that cannot return

We reproduced [Vera #1961](https://github.com/aallan/vera/issues/1961)
using `x + 10` and a promise that the result is at most 9,223,372,036,854,775,807.
The [capture](../benchmarks/cross-language-v1/vera/alternatives-overflow.json)
checks both adjacent arguments through Vera's runner and SEMAPRAX's
interpreter, both with and without a precondition.

| Input | Without a guard | With `x <= 9223372036854775797` |
| --- | --- | --- |
| 9223372036854775797 | Both return the signed maximum | Both return the signed maximum |
| 9223372036854775798 | Both stop on overflow | Both stop at the contract |

Vera reported an E500 postcondition counterexample with result
9,223,372,036,854,775,808 and left the overflow check to runtime. The driver
parsed the released diagnostic's model text and checked the exact sum.
Execution stopped before returning that value. SEMAPRAX refuted arithmetic
safety for the same argument and marked the postcondition blocked. Both
tools proved the guarded case. This distinction tells an agent to address
the arithmetic domain before changing the postcondition.

## Comparing seven available alternatives

The new [batch command](../scripts/graph_review/BATCH.md) compares up to
sixteen candidate sources with one proved saved baseline. It checks ordered
versions and aggregate input limits, stages results in private caches and
checks the baseline and toolchain at both boundaries. Only after these
checks does the session publish the new version and cache. A failed attempt
consumes request allowance. It yields no partial results.

A candidate identical to the saved bytes can reuse the proved baseline.
Repeated clear alternatives can reuse results within this request. A
refutation must be computed again. A new graph checks the compiler identity
before execution. A full receipt replay regenerates every pair cold, including
duplicates. Boundary checks assume trusted tools and stable files throughout
the operation. A transient replacement restored before the next check can
escape detection.

The [benchmark](../benchmarks/cross-language-v1/vera/alternatives-batch.json)
uses eight identity functions. Each workload includes an unchanged source,
a whitespace edit, a broken result and the same broken result with a weakened
promise. The repeated group restores and repeats earlier bytes, leaving four
unique sources. The distinct group instead moves three other declarations
with whitespace, yielding seven different sources including the baseline.

Both SEMAPRAX modes produced exactly the same bytes as every independent
cold preview. Both modes made two function proofs and six solver calls per
workload. Both flagged the broken body and the weakened guarantee. Vera
reported the broken body and accepted the candidate with a weaker contract.
Its response includes a proof delta. A caller relying on `ok` alone would
miss the regression against the original promise.

| Seven alternatives | Preview times in seconds | Initialization in seconds | Compiler hashes | Graphs | Tool inventories |
| --- | ---: | ---: | ---: | ---: | ---: |
| Repeated · sequential | 4.074, 4.046 | 0.539, 0.542 | 15 | 8 | 14 |
| Repeated · batch | 2.128, 2.143 | 0.536, 0.541 | 6 | 4 | 2 |
| Repeated · Vera | 0.292, 0.292 | 0.199, 0.036 | — | — | — |
| Distinct · sequential | 4.150, 4.067 | 0.537, 0.541 | 15 | 8 | 14 |
| Distinct · batch | 3.243, 3.234 | 0.553, 0.543 | 9 | 7 | 2 |
| Distinct · Vera | 0.296, 0.298 | 0.039, 0.037 | — | — | — |

Across two runs on this host the mean time fell from 4.060 to 2.135 seconds
with repeated alternatives (47.4%) and from 4.108 to 3.238 seconds with
distinct alternatives (21.2%). The second result includes reuse of the
unchanged baseline. Both measurements assume every proposal is available
before processing starts. An interactive editor waiting for one answer
cannot count these savings toward keystroke latency.

Vera remained faster at 0.292 and 0.297 seconds respectively. The
session implementations, verification policies and output differ.
The measurements exclude setup and fresh-oracle work. The first Vera
initialization includes process-local warmup. Timing runs used no
instrumentation. Counts come from separate passes over the SEMAPRAX
implementations. No Vera work counts are inferred from elapsed time.

## Cost of returning the answers

| Workload and reply | Bytes | cl100k_base | o200k_base |
| --- | ---: | ---: | ---: |
| Repeated · seven full previews | 179,094 | 57,771 | 58,873 |
| Repeated · one deduplicated receipt | 104,459 | 33,973 | 34,618 |
| Repeated · decisions and digest | 169 | 80 | 78 |
| Repeated · seven Vera replies | 3,675 | 1,043 | 1,072 |
| Distinct · seven full previews | 179,094 | 57,777 | 58,878 |
| Distinct · one deduplicated receipt | 180,290 | 58,385 | 59,487 |
| Distinct · decisions and digest | 169 | 75 | 74 |
| Distinct · seven Vera replies | 10,273 | 2,863 | 2,896 |

The command keeps full reports in first-occurrence order, plus one row per
input. Deduplication saved 74,635 bytes on the repeated group. With seven
distinct inputs the envelope added 1,196 bytes. The compact response uses
169 bytes for the decision vector, schema, authority and digest. It omits
diagnostics and proof details. Vera's replies include a proof delta.
The compact form is useful when an agent already holds the full evidence
and only needs to select a candidate. It cannot replace that evidence for
replay. Counts describe replies only. They exclude input tokens, transport,
tool descriptions and subsequent requests for evidence.

[Reproduction commands](../benchmarks/cross-language-v1/vera/README.md#alternative-edits-interacting-conflicts-and-integer-boundaries)
cover the live comparisons, fresh oracles and exact repeats. The work
changes local proof and review tools. It makes no claim of production
machine-code correctness, multi-host performance or a general language
ranking.

## Branch work

| OPT issue | Deliverable |
| --- | --- |
| [#1714](https://github.com/wavect/semaprax/issues/1714) | Preview a bounded set of alternative edits as one atomic session operation |
| [#1715](https://github.com/wavect/semaprax/issues/1715) | Reuse exact proved alternatives within one checked edit batch |
| [#1716](https://github.com/wavect/semaprax/issues/1716) | Exercise rollback, resource limits and cold parity for batched previews |
| [#1717](https://github.com/wavect/semaprax/issues/1717) | Enumerate every safe minimal conflict among scalar requirements |
| [#1718](https://github.com/wavect/semaprax/issues/1718) | Find all minimal premise deletions that restore an admissible input |
| [#1719](https://github.com/wavect/semaprax/issues/1719) | Make complete premise alternatives replayable with bounded summaries |
| [#1720](https://github.com/wavect/semaprax/issues/1720) | Evaluate restored domains against the original body and postconditions |
| [#1721](https://github.com/wavect/semaprax/issues/1721) | Review multiple source alternatives with one read-only command |
| [#1722](https://github.com/wavect/semaprax/issues/1722) | Replay an entire edit batch independently of speculative caches |
| [#1723](https://github.com/wavect/semaprax/issues/1723) | Deduplicate alternative reports and fit every decision in an agent budget |
| [#1724](https://github.com/wavect/semaprax/issues/1724) | Benchmark atomic and sequential previews against Vera speculative edits |
| [#1725](https://github.com/wavect/semaprax/issues/1725) | Measure token and work costs of repeated and distinct alternatives |
| [#1726](https://github.com/wavect/semaprax/issues/1726) | Compare overlapping and independent premise conflicts with released Vera |
| [#1727](https://github.com/wavect/semaprax/issues/1727) | Recompile concrete relaxed contracts and check projected verdicts |
| [#1728](https://github.com/wavect/semaprax/issues/1728) | Reproduce the overflow and postcondition boundary with both verifiers and runtimes |
| [#1729](https://github.com/wavect/semaprax/issues/1729) | Publish Vera findings on multi-edit throughput and safe correction choices |
| [#1730](https://github.com/wavect/semaprax/issues/1730) | Prove guarded identical division without losing arithmetic safety checks |
