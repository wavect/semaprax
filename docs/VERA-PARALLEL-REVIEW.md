# Vera XV · Faster startup and linked code through the return from main

Status: Comparative review.

Audience: compiler and agent tooling contributors.

On this Darwin arm64 host the opt-in SEMAPRAX worker completed seven
edits in **204.5 ms with repeats and 243.4 ms with distinct inputs**,
including setup and shutdown. Vera 0.2.11 took 350.1 and 350.7 ms.
SEMAPRAX finished first in all six paired sessions. The smallest lead
was 105.1 ms, up from 5.1 ms in the [previous study](VERA-STARTUP-REVIEW.md).

## Seven proposals

| Workload | SEMAPRAX setup | Vera setup | SEMAPRAX previews | Vera previews | SEMAPRAX total | Vera total |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| With repeats | 113.0 ms | 40.1 ms | 89.8 ms | 310.0 ms | 204.5 ms | 350.1 ms |
| All distinct | 111.2 ms | 39.6 ms | 128.9 ms | 311.1 ms | 243.4 ms | 350.7 ms |

Each cell is the median of three fresh sessions with rotated order.
The totals are medians of the actual per-session sums including shutdown.
The [paired observations](../benchmarks/cross-language-v1/vera/parallel-cost.json)
give median savings of 148.8 ms and 108.9 ms. Comparing independent total
medians gives reductions of 41.6% and 30.6%.

The [initial 2.14–3.24 s measurement](VERA-ALTERNATIVES-REVIEW.md)
used separate compiler launches. In this run the ordinary preview batches
took 1.26 and 1.87 seconds. The improvement requires the private resident
worker. Vera still starts a session about 72 ms sooner. The worker's
warm batches were a little slower than in the previous study, which
measured 81.4 and 121.9 ms. The total improvement came from setup.

## Isolating the change

Cold formatter initialization used to derive five independent renderer
translations in sequence. The [worker](../scripts/graph_review/preview_worker.rs)
now starts up to four scoped threads for the character, string, unary
operator and Boolean renderers. The launching thread builds the existing
integer graph. All five enter the normal candidate checks, including the
shared owned handoff. Thread allocation failure runs the same check inline.
Every started thread joins before readiness. Only fixed compiler examples
participate. User proposals are still processed in order.

The [launch experiment](../benchmarks/cross-language-v1/vera/parallel-launch.json)
alternated two modes of one executable. Both check identical fixed inputs
and shut down on EOF. Across ten pairs the parallel mode finished first
ten times. Its median dropped from 169.8 to 61.1 ms. The timer includes
process creation, readiness and exit. It excludes Python inventory work
and proposals, so these numbers cannot be added to the session totals.

The [live measurements](../benchmarks/cross-language-v1/vera/parallel-session.json)
kept the same inputs, order, six solver calls per batch and refusal sequence.
The worker pinned 65,292,536 bytes of compiler and solver data. The
[CLI comparison](../benchmarks/cross-language-v1/vera/parallel-cli.json)
checked 17 pairs of statuses and output bytes including both baseline
graphs and witness traces. The [build record](../benchmarks/cross-language-v1/vera/parallel-build.json)
shares the earlier optimized compiler library and CLI. New timings include
no compiler rebuild, package installation or cold answer validation.

This comparison measures corresponding workloads through different APIs
in an already running Python host. Session startup includes the compiler
child. The executable and files can be warm in the OS cache. Results on
a single host with three rotations do not establish release performance,
single-edit latency or performance on another core count.
[Reproduction and archive checks](../benchmarks/cross-language-v1/vera/PARALLEL.md)
describe both clocks and how to repeat the comparison.

## What the linked proof covers

The [v4 study](../proofs/darwin-countdown/study-v4.json) rebuilds the
production native countdown and binds **257 distinct instruction
locations** across the main function, recursive helper, status arena and
ASCII domain check. This includes untaken branches. The count measures
the bound layout. The earlier helper proof stopped
at RET and assumed the status operation succeeded.

- [Main entry](../proofs/darwin-countdown/Entry.lean) connects the
  source literal to the actual call, a depth of one and an empty arena.
- [Status publication](../proofs/darwin-countdown/Arena.lean) and
  [the runtime bridge](../proofs/darwin-countdown/Runtime.lean) derive
  token one from the fixed depth record and the available slot. A full
  arena or missing storage refuses. The recursive proof propagates the
  token without publishing a result.
- [Caller continuations](../proofs/darwin-countdown/Exit.lean) and
  [the observable theorem](../proofs/darwin-countdown/Outcome.lean)
  join the source frame to the modeled output calls, stack guard and
  return from main. The parent stack pointer and return PC are restored.

Inputs 1, 3, 17 and 254 printed zero and exited 0. Inputs 255 and 300
reported depth exhaustion on stderr, produced no stdout and exited 73.
The validator compares actual process output and interpreter decisions
after checking the image. All six executables retain the prior study's
image hashes.

The [trusted boundary](../proofs/darwin-countdown/README.md#trusted-boundary)
includes the extractor, A64 instruction and block models, loader, disjoint
memory, ABI and ordinary libc behavior. This is a per-image result for
one admitted family. General compiler correctness, other processor
architectures, arbitrary status records and libc internals remain outside
the proof.

## Implementation record

- Worker initialization and comparison · [#1809](https://github.com/wavect/semaprax/issues/1809), [#1810](https://github.com/wavect/semaprax/issues/1810), [#1811](https://github.com/wavect/semaprax/issues/1811)
- Status arena and main entry · [#1812](https://github.com/wavect/semaprax/issues/1812), [#1813](https://github.com/wavect/semaprax/issues/1813), [#1814](https://github.com/wavect/semaprax/issues/1814)
- Native reproduction and evidence · [#1815](https://github.com/wavect/semaprax/issues/1815), [#1816](https://github.com/wavect/semaprax/issues/1816), [#1817](https://github.com/wavect/semaprax/issues/1817)
- Main continuations and observable outcome · [#1818](https://github.com/wavect/semaprax/issues/1818)
