# Follow-up on contract testing, source layouts and schema coverage

Status: Follow-up study of selected workloads.

Audience: Compiler contributors and benchmark maintainers.

This audit revisits limitations recorded in seven earlier studies. The new
measurements use a local SEMAPRAX compiler on Darwin arm64. They compare
different SEMAPRAX review strategies. No competitor was rerun for this audit.

## A failure that pairwise testing missed

The [Vera coverage study](VERA-COVERAGE-REVIEW.md) and
[Intent interaction study](INTENT-INTERACTIONS-REVIEW.md) left open what
happens when a bug depends on more than two arguments. The
[new fixture](../benchmarks/cross-language-v1/vera/interaction_trial.py)
promises zero, but returns one when its arguments are false, true and true.

Five executions hit every pair target and passed. Raising the strength
to three added three executions. One produced a postcondition failure at
exactly that input. All eight Boolean combinations were then covered.
The four-integer function in the same module shows why including more
targets does not by itself establish more complete testing.

| Strength | Boolean hits / targets | Integer hits / targets | Integer targets left open | Compact o200k tokens | Map o200k tokens |
| --- | ---: | ---: | ---: | ---: | ---: |
| 2 | 19 / 19 | 117 / 171 | 54 | 666 | 172 |
| 3 | 27 / 27 | 181 / 671 | 490 | 3,716 | 341 |
| 4 | 27 / 27 | 197 / 1,296 | 1,099 | 8,273 | 553 |

The costs cover the entire module, including its entry point. The
[recorded results](../benchmarks/cross-language-v1/vera/interaction-cost.json)
also include bytes, cl100k tokens, per-function outcomes, tool identities
and full-receipt digests. The [coverage map](../scripts/graph_review/TRIAL_MAP.md)
keeps each target's state and hit bit. Retain the full report to examine
individual witnesses and their interpreter outcomes.

The integer planner screened 625 complete boundary vectors in each run
and exhausted the same 16-execution limit. It had no remaining slots for
solver queries. [Independent accounting](../scripts/graph_review/pair_coverage.py)
reconstructed the strength-four result from one domain hit, 20 singles,
96 pairs, 64 triples and 16 full assignments. No unsampled assignment was
classified as unreachable. The [trial guide](../scripts/graph_review/PAIR_TRIALS.md)
explains the ordering and budgets. See [#2535](https://github.com/wavect/semaprax/issues/2535),
[#2536](https://github.com/wavect/semaprax/issues/2536) and
[#2538](https://github.com/wavect/semaprax/issues/2538).

Reproduce with an absolute compiler path, an existing private scratch
directory and Python with the [solver setup](../scripts/graph_review/BODY_PROOF.md#run),
`tiktoken==0.12.0` and both tokenizers cached. A different compiler digest
requires a fresh capture. Remove the verify option to print one.

```sh
D=benchmarks/cross-language-v1/vera
"$PYTHON" -I -B "$D/interaction_trial.py" --compiler "$SPX" --scratch "$SCRATCH" \
  --verify "$D/interaction-cost.json"
```

## Which contract caught the change?

The [Kōdo mutation study](KODO-EIGHTH-REVIEW.md) asks whether an assertion
detects a changed implementation. With [failure tracing](../scripts/graph_review/MUTATION.md),
a second run can also attribute a failed postcondition. In the original
fixture, the failure belongs to the assertion root `test.zero`. Adding a
postcondition to `demo.choose` makes the same body change fail inside that
helper first. Both runs keep the detection verdict. The trace must bind
the same input, revision, root and outcome, with a matching clause in the
reachable graph. An incomplete trace cannot establish attribution. The
current trace entry requires a zero-argument i64 function.
See [#2531](https://github.com/wavect/semaprax/issues/2531).

## Executable alternatives on compact and CRLF input

The [Rattle ambiguity study](RATTLE-TWENTY-EIGHTH-REVIEW.md) constructs a
second verified body for an underspecified contract. Its original layout
assumptions excluded the [Thera follow-up's compact format](THERA-PARITY-REVIEW.md).
The [demonstrator](../scripts/graph_review/REFINEMENT.md) now uses compiler
outline ranges bound to the exact compact source and preserves CRLF byte
offsets in multiline files. Replay reconstructs both private insertions,
checks the other declarations and repeats the proof and interpretation.
Mixed line endings and unsupported headers refuse demonstration. This
covers source-level witnesses. General production compiler correctness
remains open in [#2528](https://github.com/wavect/semaprax/issues/2528).
See [#2533](https://github.com/wavect/semaprax/issues/2533) and
[#2534](https://github.com/wavect/semaprax/issues/2534).

## Which properties did a successful schema evaluate?

The [AILANG validator study](AILANG-NINETEENTH-REVIEW.md) identified a
gap when a closed object obtains its keys from a local reference.
A direct reference now contributes its own keys and the keys of its
acyclic reference chain. Within an alternative, the entire contribution
depends on that branch succeeding. This matters when an unsuccessful
branch contains a permissive `additionalProperties` rule.

The [nine new cases](../scripts/json_schema/extended_cases.py) ran under
both extended and structural generation. The interpreter, generated C
and Core Wasm agreed on the expected results, including the specific
failure for an extra key. [Extended captures](../scripts/json_schema/local-extended.json)
can be replayed as `coverage-reference` and `coverage-chain` with the
[validator driver](../scripts/json_schema/EXTENDED.md). Nested same-instance
applicators in a reference target remain outside v2 and v3. The later
[v4 replay](AILANG-TWENTY-SIXTH-REVIEW.md) covers nested targets.
See [#2532](https://github.com/wavect/semaprax/issues/2532) and
[#2537](https://github.com/wavect/semaprax/issues/2537).

## Other limits still visible in the studies

- [AiLangCore](AILANGCORE-SCALE-REVIEW.md) exposed the per-map capacity
  limit. The earlier 100,000-key example uses two maps. A single map of
  that size remains outside the current profile.
- [Intent](INTENT-BURSTS-REVIEW.md) and [Thera](THERA-PARITY-REVIEW.md)
  still have first-response advantages on the respective local workloads.
  Thera's whitespace control remains shorter in tokens than compact
  SEMAPRAX. The editor supports a bounded set of cross-file renames.
- [AILANG](AILANG-TWENTY-THIRD-REVIEW.md) supports richer language-level
  data dependencies. SEMAPRAX's structured flow review remains a bounded
  analysis of supported programs. A sample or review does not certify
  general information-flow enforcement.
