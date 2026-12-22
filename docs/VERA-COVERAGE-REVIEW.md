# Vera XI · What does a successful edit check establish?

Status: Comparative review.

Audience: compiler and agent tooling contributors.

A verifier can accept a rewrite that changes the answer. A test generator
can run many trials without exercising every combination. An editor can
spend more time starting tools than proving the changed function. This study
separates those questions using Vera 0.2.11 throughout. The graph study identifies its isolated build separately.

The [upstream revision](https://github.com/aallan/vera/tree/8002da37a1d07531b062e543ecf0e3c5e472f6ae),
[0.2.11 release](https://github.com/aallan/vera/releases/tag/v0.2.11),
100 open issue titles and eight open PR titles matched the
[previous study](VERA-ALTERNATIVES-REVIEW.md). The new experiments follow
three parts of the upstream design.

| Upstream work | Question for SEMAPRAX |
| --- | --- |
| [Contract strength #2062](https://github.com/aallan/vera/issues/2062), [roadmap PR #2063](https://github.com/aallan/vera/pull/2063) and [self-repair #1893](https://github.com/aallan/vera/issues/1893) | Can an agent distinguish a preserved promise from a preserved result across the entire module? |
| [Input generation #440](https://github.com/aallan/vera/issues/440) and [mutation coverage #1941](https://github.com/aallan/vera/issues/1941) | Can a reviewer see the target combinations that were reached, excluded by a precondition or left open? |
| [Library reuse PR #2066](https://github.com/aallan/vera/pull/2066), [worker PR #2057](https://github.com/aallan/vera/pull/2057) and [resource limits #239](https://github.com/aallan/vera/issues/239) | How much does sharing one compiler process help after proof reuse is already enabled? |

The PRs are design references. Measurements use the released package.
[Reproduction commands](../benchmarks/cross-language-v1/vera/README.md#compiler-reuse-behavior-checks-and-trial-coverage)
include the exact adapters, scratch setup and replay procedures.

## One compiler request for distinct sources

Vera's [speculative edit](https://github.com/aallan/vera/blob/v0.2.11/vera/lsp/extensions.py#L242-L289)
runs in a [verification session](https://github.com/aallan/vera/blob/v0.2.11/vera/obligations/session.py#L120-L195).
That helps an editor reuse work across successive revisions. Our previous
experiment already retained a proved baseline, proof rows and contract
comparisons. It still had to start and authenticate the compiler for each
new standalone graph.

The new [graph protocol](GRAPH-BATCH-V1.md) compiles up to sixteen standalone
sources in one process. It verifies each independently and returns the
original graph bytes with ordered input digests. A late error discards the
staged output. Compiler admission and the graph format stay the same.
The [optional client](../scripts/graph_review/BATCH.md) checks the selected
executable, request, item count, order and source identities. Graphs stay
private to the operation. Repeated refutations still require their own
proof decisions and failure replay. Full receipt verification regenerates
each pair from scratch.

The [trial](../benchmarks/cross-language-v1/vera/coverage-grouped.json)
compares the two batch modes on identical inputs. The repeated group has
four unique texts and the distinct group seven, each including the saved
baseline. The graph count includes one extra graph used by failure replay.
The compiler also runs the interpreter and contract trace. The two timed
sequences per mode include edit packet construction and exclude setup.
Process and hash counters come from separate instrumented runs.

**Build boundary.** macOS reported memory pressure during the library
build. This run uses the [isolated harness](../benchmarks/cross-language-v1/vera/README.md#isolated-graph-measurements)
for both graph modes. The new Rust module links to a previously built
SEMAPRAX library. The interpreter and the following two studies use the
prior CLI. A [separate comparison](../benchmarks/cross-language-v1/vera/coverage-isolation.json)
records the library, executable and source hashes. Every one of the
14 grouped graphs matched the reference CLI byte for byte. The smaller
harness changes startup and hashing costs. A fresh integrated CLI build
and its timings remain unverified.

| Seven alternatives | Preview times (s) | Setup times (s) | Compiler processes | Graph invocations | Compiler hashes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Repeated · ordinary | 2.866, 2.754 | 0.604, 0.620 | 6 | 4 | 6 |
| Repeated · grouped | 1.825, 1.829 | 0.605, 0.613 | 4 | 2 | 4 |
| Repeated · Vera | 0.356, 0.350 | 0.260, 0.045 | — | — | — |
| Distinct · ordinary | 4.228, 4.265 | 0.608, 0.608 | 9 | 7 | 9 |
| Distinct · grouped | 1.861, 1.909 | 0.609, 0.669 | 4 | 2 | 4 |
| Distinct · Vera | 0.371, 0.391 | 0.050, 0.051 | — | — | — |

Grouping cut mean preview time from 2.810 to 1.827 seconds with repeats
(35.0%) and from 4.246 to 1.885 seconds with distinct texts (55.6%).
The extra distinct texts avoid five compiler starts instead of two. Both
modes ran exactly two fresh body proofs per workload. Every reply matched
the independent cold run, including rejection of the broken body and the
weakened contract.

Vera remained faster at 0.353 and 0.381 seconds on average. Its in-process
edit request checks the proposed program against its own contracts. It
accepted the weakening. SEMAPRAX also checks compatibility and replays
failures. The modes do different work, and two runs cannot establish a
general latency advantage. For further optimization, the four remaining
compiler calls and binary reads deserve measurement before adding workers.

A [second run](../benchmarks/cross-language-v1/vera/coverage-rebuilt-grouped.json)
used the checked-in harness rebuilt with its relative module path.
[All 14 graphs matched again](../benchmarks/cross-language-v1/vera/coverage-rebuilt-isolation.json).
Process counts and decisions were identical. Mean ordinary and grouped
times were 3.376 and 1.925 seconds with repeats and 4.457 and 1.896 seconds
with distinct inputs. Vera averaged 0.553 and 0.351 seconds. The variation
is a reason to report process counts alongside timings.

## When a verified optimization changes the answer

[Vera #2062](https://github.com/aallan/vera/issues/2062) describes two
ways a repair can look successful. An edit can weaken an explicit promise,
or change an answer the promise leaves unspecified. Preventing contract
changes only covers the first case.

The [fixed trial](../benchmarks/cross-language-v1/vera/coverage-fixed.json)
starts with `score(1234567)` returning zero. That is the only input allowed
by the precondition. Any nonnegative result meets the promise. In SEMAPRAX
`main` never calls `score`. A check limited to the entry point would miss
each change. Vera checks each proposed function against its written
contract. The ordinary SEMAPRAX preview additionally compares contracts
with the saved version. The [fixed profile](../scripts/graph_review/BEHAVIOR_BATCH.md)
checks every changed supported body under the original specification.

| Body | Postcondition | Vera verification | Ordinary preview | Fixed profile |
| --- | --- | --- | --- | --- |
| `0 + 0` | result ≥ 0 | pass | clear | clear |
| `1` | result ≥ 0 | pass | clear | different result |
| `-1` | true | pass | breaking contract | breaking contract |
| `1` again | result ≥ 0 | pass | clear | different result |

The interpreter reproduced both predicted results, zero and one, for
the same argument. The duplicate retains its own decision and shares
the evidence. A caller intentionally changing behavior should request
a separate review. These decisions carry no authority to edit the source.

| Four replies combined | Bytes | cl100k_base | o200k_base |
| --- | ---: | ---: | ---: |
| Ordinary full batch | 34,196 | 13,593 | 13,784 |
| Ordinary decisions | 163 | 67 | 67 |
| Fixed specification with evidence | 35,588 | 14,053 | 14,256 |
| Fixed decisions with reasons | 285 | 102 | 104 |
| Vera semantic summaries | 1,190 | 330 | 331 |

The two pinned tokenizers count the serialized replies. Each SEMAPRAX
command verified the full receipt before returning compact decisions. Four fixed decisions and their
reason codes fit in 104 `o200k_base` tokens, down from 14,256 tokens for
the evidence. This saves context when an agent needs only the decisions.
A reviewer who needs inputs or proof details must retain the full receipt.
The Vera row counts four timing-free summaries with different fields.
These sizes exclude prompts and source input. They measure response cost
on this task, with no inference about language-wide token efficiency.

## Which inputs did the generator exercise?

The [pair trial](../benchmarks/cross-language-v1/vera/coverage-pair.json)
uses two Boolean arguments so we can independently enumerate the whole
domain. Both functions return zero and promise zero. One accepts every pair,
the other requires equal arguments. We asked [Vera's test command](https://github.com/aallan/vera/blob/v0.2.11/vera/cli.py#L1723-L1734)
for up to 100 trials with distrust enabled so a proved contract would
still get a runtime check. The adapter observes the real
[Wasm trial runner](https://github.com/aallan/vera/blob/v0.2.11/vera/tester.py#L665-L680)
and reconciles its arguments and statuses with the reported totals.

| Admitted inputs | Vera executions | Distinct Vera pairs | SEMAPRAX executions | Reached targets | Unreachable targets |
| --- | ---: | ---: | ---: | ---: | ---: |
| All four pairs | 4 | 4 | 4 | 9 | 0 |
| Equal pairs only | 2 | 2 | 2 | 7 | 2 |

**Both tools exercised exactly the same six valid pairs.** Every execution
passed. The nine [SEMAPRAX targets](../scripts/graph_review/PAIR_TRIALS.md)
are the domain itself, four single-argument values and four joint assignments.
A single execution can hit several targets. The correlated case records
why the two mixed pairs have no witness. On larger domains, a reviewer can
also see which queries timed out or exhausted the budget and whether a
different sample covered their target anyway.

This example exhausts two tiny domains. With four `i64` arguments, the
same strategy yields 171 targets and permits only 96 queries and 16 distinct
samples per function. It reports incomplete work. Even covering every
boundary pair would leave interior values and higher-order interactions
untested. Algebraic data construction discussed in Vera #440 and mutation
scores in #1941 are separate problems.

## How to use the results

- For editor throughput, measure process startup and repeated hashing before
  increasing parallelism. Grouping preserves the ordinary proof answers.
- For an optimization, check the contract and the old result separately.
  A counterexample at one admitted input is enough to reject equivalence.
- For generated tests, count distinct inputs and account for gaps. Keep
  solver classifications separate from observed executions.

The scalar proofs depend on graph lowering, solver and interpreter
agreement. These experiments establish no general backend correctness
theorem. The measurements are local to the pinned builds and fixtures.

## Implementation record

| OPT issue | Work |
| --- | --- |
| [#1731](https://github.com/wavect/semaprax/issues/1731) | Hold every checked signature and contract fixed during body optimization |
| [#1732](https://github.com/wavect/semaprax/issues/1732) | Compare all changed scalar bodies even under weak promises |
| [#1733](https://github.com/wavect/semaprax/issues/1733) | Replay the first observable difference for each changed function |
| [#1734](https://github.com/wavect/semaprax/issues/1734) | Compress and independently replay fixed-contract batch decisions |
| [#1735](https://github.com/wavect/semaprax/issues/1735) | Generate checked standalone graphs for independent alternatives in one process |
| [#1736](https://github.com/wavect/semaprax/issues/1736) | Bound graph batch memory and enforce all-or-nothing protocol conformance |
| [#1737](https://github.com/wavect/semaprax/issues/1737) | Authenticate a multi-source compiler reply for incremental previews |
| [#1738](https://github.com/wavect/semaprax/issues/1738) | Reuse one checked compiler process across distinct alternatives |
| [#1739](https://github.com/wavect/semaprax/issues/1739) | Expose grouped compilation on the bounded alternative review command |
| [#1740](https://github.com/wavect/semaprax/issues/1740) | Generate pairwise boundary trials with ordered precondition safety |
| [#1741](https://github.com/wavect/semaprax/issues/1741) | Replay selected pairwise witnesses and count actual coverage |
| [#1742](https://github.com/wavect/semaprax/issues/1742) | Keep coverage gaps visible in compact trial evidence |
| [#1743](https://github.com/wavect/semaprax/issues/1743) | Measure grouped compiler execution on repeated and unique proposals |
| [#1744](https://github.com/wavect/semaprax/issues/1744) | Compare successful weak-contract rewrites with fixed-spec behavior review |
| [#1745](https://github.com/wavect/semaprax/issues/1745) | Measure input-generation coverage against Vera on correlated arguments |
| [#1746](https://github.com/wavect/semaprax/issues/1746) | Publish reproducible comparisons for compiler reuse, behavior checks and trial coverage |
