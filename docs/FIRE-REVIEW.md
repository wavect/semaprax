# Fire on first attempts, contracts and silent errors

Status: Comparative review, 26 December 2026.

Audience: language designers, compiler developers and benchmark maintainers.

[Fire source](https://github.com/justrach/firelang/tree/0ba340e06ceeb5dc32e968398c44733c4bfcb0e5) · [SEMAPRAX source](https://github.com/wavect/semaprax/tree/322668b6baf245d0c18f6b7a6d9972780f051ccd) · [Review request](https://github.com/wavect/semaprax/issues/3079)

Fire's most useful experiment separates programs that failed to build from
programs that built and silently returned a wrong answer. A compiler can
improve its first-attempt score while still missing many planted mistakes.
This review reads the authors' reports and our source. We ran neither
compiler and obtained no new speed or model-usage measurements.

## What counted as a success?

Three model sizes each attempted 16 tasks. In
[round 3](https://github.com/justrach/firelang/blob/0ba340e06ceeb5dc32e968398c44733c4bfcb0e5/bench/crucible/results/2026-12-round-3/README.md)
the authors froze Fire at `5d3eb45`. They had already seen the tasks while
developing the language. In
[round 4](https://github.com/justrach/firelang/blob/0ba340e06ceeb5dc32e968398c44733c4bfcb0e5/bench/crucible/results/2026-12-round-4/README.md)
an experimental compiler inserted runtime checks where a proof was missing.
The authors say that prototype was outside the published compiler.

| Outcome | Round 3 | Round 4 |
| --- | ---: | ---: |
| Correct first attempt | 32/48 | 42/48 |
| First attempt failed to build | 15/48 | 4/48 |
| First attempt built and gave wrong results | 1/48 | 2/48 |
| Eventually solved | 48/48 | 48/48 |
| Result-changing mutations that escaped detection | 101/143 | 96/144 |

The extra ten first-attempt successes came with eleven fewer build failures
and one additional wrong result. The sample is too small to infer a change
in wrong-result risk. The mutation sets also differ. Replaying the same
submissions on a later prototype yielded 45/48, with no new agent attempts.

## What does a check establish?

The [Fire safety model](https://github.com/justrach/firelang/blob/0ba340e06ceeb5dc32e968398c44733c4bfcb0e5/SECURITY.md)
distinguishes checked code, the trusted compiler and the host runtime.

| Question | Fire, as documented | SEMAPRAX at the reviewed revision |
| --- | --- | --- |
| Can a checked operation fault? | Ordinary checked code must establish range, divisor and access conditions on reachable paths. Wrapping operations have different semantics. | [Contract verdicts](CONTRACTS-AND-TESTS-FACTS-V1.md) distinguish static reasoning, samples and runtime checks. A [file law](FILE-LAWS-V1.md) may hold whenever it returns and still fail to return a value for some inputs. |
| Can an agent check a stronger claim? | The portable scalar verifier replays obligations in Lean and audits axioms. The frontend and translation remain shared. | A [Wasm receipt](../proofs/kernel-stack/codec/README.md) addresses delivered bytes for admitted exports. It reports exclusions. A source-level solver result alone cannot establish that claim. |
| What if the contract is weak? | Fire recommends deliberately breaking the body to check whether the specification catches it. | [Result mutations](PROPERTY-MUTATIONS-V1.md) probe guarantees. A [contract lock](CONTRACT-LOCK-V1.md) detects edits to the specification itself. A locked weak specification can still admit a wrong answer. |
| What can the program touch? | Programs inherit host permissions. The trust inventory identifies foreign symbols and runtime assumptions. | [Effect reports](CAPABILITY-MANIFEST-V1.md) describe target support. A [run policy](HOSTED-COMMAND-BUDGETS-V1.md) meters granted operations. Neither a symbol inventory nor an effect report confines arbitrary native code. |

Fire explicitly excludes stack and heap exhaustion from its guarantee.
SEMAPRAX tracks native resource failures in
[#2993](https://github.com/wavect/semaprax/issues/2993). A mathematical
termination argument alone gives neither implementation a physical memory
bound.

## Speed and token cost

The [Fire overview](https://github.com/justrach/firelang/blob/0ba340e06ceeb5dc32e968398c44733c4bfcb0e5/README.md)
reports that its outputs matched C on 20 kernels on two Macs. Fire led on
the two tree kernels and C on the other 18. The separate round 4 report
gives median runtime ratios of 1.8 to 2.4 relative to the fastest of Rust,
Zig and Go. That timing used a later prototype than the one the agents
used. Neither study includes a matched SEMAPRAX executable.

First-attempt counts leave prompt size, repairs and repeated diagnostics
unmeasured. For a matched comparison, retain the
[agent-task accounting](AGENT-TASK-COMPARISON-V1.md) for all failed and
successful attempts. Give each language the same model, tools, fresh tasks,
numeric domains and hidden cases. Report provider input, cached input and
output tokens separately from bytes presented to the model. Time checking,
compilation and execution separately. Keep every changed-output mutation
whose result the reference oracle can distinguish, including those accepted
silently. Changing overflow semantics or relaxing a required proof changes
the task.
