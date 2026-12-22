# Vera XIV · Seven edits from startup to shutdown

Status: Comparative review.

Audience: compiler and agent tooling contributors.

The opt-in SEMAPRAX worker finished first in all six paired sessions on
this Darwin arm64 host. With seven distinct proposals the smallest lead
was **5.1 ms**. That is a narrow margin for a local benchmark.

| Seven proposals | SEMAPRAX setup | Vera setup | SEMAPRAX previews | Vera previews | SEMAPRAX total | Vera total |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| With repeats | 202.8 ms | 39.7 ms | 81.4 ms | 294.8 ms | 286.5 ms | 334.5 ms |
| All distinct | 204.1 ms | 39.6 ms | 121.9 ms | 301.0 ms | 330.7 ms | 340.8 ms |

## What changed

The [initial study](VERA-ALTERNATIVES-REVIEW.md) recorded 2.14–3.24 s
for SEMAPRAX previews. [Keeping the compiler resident](VERA-RESIDENT-REVIEW.md)
cut the warm batch to 116–167 ms. That still left a 472–497 ms total.
Vera continues to have much lower setup cost. For a single proposal the
seven-edit numbers offer no guarantee of an advantage.

1. The first graph dominated setup. The [phase probe](../scripts/graph_review/first_graph.rs)
   uses one pinned source, checks five repeats against its first graph and
   hashes the exact CLI output including the final newline. The median cold
   graph dropped from 223.8 to 153.9 ms across three launches per profile.
   All six matched the standard CLI. The [build inventories and samples](../benchmarks/cross-language-v1/vera/startup-phases.json)
   record the opt-in LLVM O1 module passes, disabled library debug assertions
   and enabled overflow checks. No compiler verification step was removed.
2. While the worker initializes its compiler, the parent now inventories
   the solver and tools. Startup includes this work. Before sending the
   first source, the client requires readiness within the original deadline,
   checks the executable again and rejects unsolicited bytes. Setup still
   proves the baseline in that same process.
3. Full file checks now reuse a 512 KiB buffer. On the local worker, 20
   reads per size gave medians of 2.00 ms with the old 1 MiB reads and
   1.97 ms with the reusable buffer. The reason to keep the buffer is the
   reduction in temporary allocations. Smaller 64 KiB reads took 2.64 ms.
   Every byte is still compared, including length and trailing-byte checks.
   In this capture the pinned worker and solver occupied 65,242,088 bytes.

## How to interpret the comparison

Follow the [reproduction steps](../benchmarks/cross-language-v1/vera/STARTUP.md).
The [raw timing capture](../benchmarks/cross-language-v1/vera/startup-session.json)
rotates three modes in an already running Python process. Each cell is
a median of three fresh sessions. Each total includes shutdown in the same
sample. The ordinary SEMAPRAX batch took 1.41 s and 2.09 s in this build.
Vera used version 0.2.11. The two languages check their corresponding
fixtures through different APIs. These times exclude installation, build
and independent validation. They do not predict hosted or editor latency.

The [paired differences](../benchmarks/cross-language-v1/vera/startup-cost.json)
show median time saved of 48.9 ms with repeats and 10.6 ms for distinct
edits. Differences between independent medians are 48.1 and 10.0 ms.
The first measured batch covers setup in both cases. The break-even
calculation extrapolates constant per-batch costs and is bounded by the
session request cap. It cannot predict how a changing cache will behave.

The timing driver checks every reply against independently generated
answers. Both workloads preserve the decision sequence `0 0 3 3 0 0 0`,
six solver calls, eleven contract comparisons and one witness replay.
The [CLI comparison](../benchmarks/cross-language-v1/vera/startup-cli.json)
compares all 17 status and byte pairs across both workloads including
baseline graphs, interpreter calls and traces. Each CLI invocation uses
the same library as the worker. The [offline checker](../benchmarks/cross-language-v1/vera/startup_cost.py)
checks producer identities and report positions against archived evidence
when the producer matches. For changed producers the live comparison
remains necessary. Digests alone cannot establish what ran. The
[archive audit](../benchmarks/cross-language-v1/vera/STARTUP.md#check-the-archive)
also checks the native compiler and proof identities against this study.

## Linked machine code

The [v3 receipt](../proofs/darwin-countdown/study-v3.json) covers fresh
production native builds for arguments 1, 3, 17, 254, 255 and 300. The
first four returned zero. The final two reported depth exhaustion with
exit 73 and no standard output. Interpreter results agreed.

For each binary the validator extracts **70 distinct A64 instruction
locations** in the countdown helper. The entry and epilogue add 27 to
the [previous 26](VERA-RESIDENT-REVIEW.md#what-lean-checked-in-the-production-binary).
The status path adds another 17. Lean checks the linked words and connects
the [recursive executions](../proofs/darwin-countdown/README.md#recursive-execution)
to the source frame relation. Success publishes zero. Depth failure
propagates the same nonzero status through each caller and leaves its
output unchanged. Both paths restore the stack, return PC and entry depth.
The proof covers nonnegative signed inputs at entry depths 1 through 256
under the documented stack and guard conditions.

This is translation validation for one production helper layout. The
status block assumes a successful arena push. The A64 model, extraction,
physical memory separation, ABI and loader remain trusted. The proof does
not establish arbitrary compiler lowering, other targets, runtime internals
or process startup. A different layout requires fresh validation.

## Implementation record

- Startup, companion builds and exact tool reads · [#1793](https://github.com/wavect/semaprax/issues/1793), [#1801](https://github.com/wavect/semaprax/issues/1801), [#1804](https://github.com/wavect/semaprax/issues/1804), [#1805](https://github.com/wavect/semaprax/issues/1805)
- Comparison and evidence · [#1794](https://github.com/wavect/semaprax/issues/1794), [#1795](https://github.com/wavect/semaprax/issues/1795), [#1800](https://github.com/wavect/semaprax/issues/1800), [#1803](https://github.com/wavect/semaprax/issues/1803), [#1808](https://github.com/wavect/semaprax/issues/1808)
- Linked entry, return and replay · [#1796](https://github.com/wavect/semaprax/issues/1796), [#1797](https://github.com/wavect/semaprax/issues/1797), [#1798](https://github.com/wavect/semaprax/issues/1798), [#1799](https://github.com/wavect/semaprax/issues/1799)
- Recursive success, continuation and depth failure · [#1802](https://github.com/wavect/semaprax/issues/1802), [#1806](https://github.com/wavect/semaprax/issues/1806), [#1807](https://github.com/wavect/semaprax/issues/1807)
