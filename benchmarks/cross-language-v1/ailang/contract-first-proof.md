# Remove repeated reads and polling from the first proof

The [archive comparison](#single-archive) addresses
[#3957](https://github.com/wavect/semaprax/issues/3957). With the prepared
solver, the first proof took 228.14 ms and the sampled tree peaked at
88.0 MiB. AILANG remained faster on first proof and replay.
The earlier [scheduler observations](contract-first-proof-macos.json)
remain separate from the [archive observations](contract-archive-macos.json).

## Earlier scheduler measurements

The repeated comparison used the [preceding optimized binary](contract-overlap.md)
(`e044c7d32032`) and `09c740b724` (`3d14cf2adc75`) in that order for
default and reverse order for prepared. Both used the same external SSD,
macOS arm64, opt-level 2, 64 codegen units and LTO off. There were unrelated
compiler changes between builds. Times are medians in ms. Peaks in MiB
are the maximum sampled tree and the kernel peak for the leader.

| Sequence | First | Overflow | Repair | Tree | Leader |
| --- | ---: | ---: | ---: | ---: | ---: |
| Earlier default session | 407.24 | 145.35 | 68.65 | 104.6 | 94.2 |
| New default session | 417.75 | 114.10 | 48.72 | 110.7 | 94.4 |
| New default fresh | 314.26 | 353.90 | 304.33 | 178.3 | 162.5 |
| AILANG alongside new default | 54.84 | 78.65 | 48.81 | 62.9 | 36.4 |
| Earlier prepared session | 348.94 | 142.37 | 69.80 | 106.8 | 70.6 |
| New prepared session | 369.50 | 121.14 | 50.39 | 108.1 | 72.7 |
| New prepared fresh | 253.41 | 299.75 | 248.04 | 180.3 | 145.0 |
| AILANG alongside new prepared | 49.65 | 71.46 | 49.09 | 37.8 | 35.8 |

The first run (`bench-*`) had opening medians of 404.89 and 338.51 ms in
the two new sessions, including a separate fresh process that took 1,590 ms.
That variance motivated the paired control (`paired-*`). The two runs are
kept separate. All session receipts agreed byte for byte with their fresh
counterparts and both new configurations agreed across rounds.

In the first instrumented default proof, Python worker imports took 32.57 ms,
Z3 import 75.50 ms, the background compiler snapshot 103.69 ms, graph
generation including identity checks 145.56 ms and solver checks 0.83 ms.
Prepared values were 32.84, 16.54, 47.29, 75.66 and 0.87 ms. These intervals
overlap. The largest graph or interpreter child in either profile reached
27.42 MiB by wait4. One timing sample per profile cannot establish causality.
The original 295.34 ms session and sampled 196.4 MiB tree belong to a
different run. The new paired session used less sampled memory than that
historical run but slightly more than the paired control.

## What changed

- **Child waits.** The graph and interpreter children ran through
  `subprocess.run(timeout=60)`. On POSIX, CPython then sleeps between exit
  checks for 0.5, 1, 2, 4 ms and so on up to 50 ms. Without launch time the
  checks fall near 0.5, 1.5, 3.5, 7.5, 15.5, 31.5 and 63.5 ms, so a child that
  ends just after one check waits for the next. The profiled interpreter
  took 24 or 44 ms for the same work, which polling may partly explain.
  `review.run_child` now blocks until exit. A timer kills the child at the
  same 60 second deadline.
- **First inventory.** An opening session read the solver library, the
  live compiler and the other tools three times. If the complete first request
  is already on the pipe, the first proof's own checks now establish the pin,
  leaving two of each. A session opened before its first request still pins
  the tools immediately and checks them again after the wait.
- **Graph creation.** The compiler child needs neither Z3 nor the analysis
  modules. It now runs while the main thread imports Z3 and inventories the
  tools. Both finish, and the tools must match the pin, before analysis.
  This applies to fresh commands and to every session request. Fresh
  commands also overlap their two final identity checks.

Each graph still follows a byte comparison of the live compiler. Every reply
still follows a complete second inventory and a reread of the source. No
timestamp replaces a digest and no verdict is stored. The receipt format is
unchanged. Tool digests differ from earlier builds because the bundled
modules changed.

## Single archive

The measurements above staged every bundled module as its own file. Each
was created, imported, read by every inventory and unlinked. The launcher now
writes one archive. The [loader](../../../scripts/graph_review/bundle_loader.py)
checks its digest and imports from the verified bytes. Every inventory
rereads and hashes the archive, so same-length drift still stops a session.

### Matched runs

On the same Apple M3 Pro and external SSD, compare optimized control
`3d14cf2adc75` with `e0f1883049eb` (source at `2d0f2c2b82` plus the
archive changes, opt-level 2, 64 codegen units, LTO off). The latter
includes other compiler changes. Run order was control, archive, prepared
archive, prepared control. Each row has three cold sessions with OS caches
available. Times are medians in ms. Tree and leader are maximum MiB as above.

| Sequence | First | Overflow | Repair | Tree | Leader |
| --- | ---: | ---: | ---: | ---: | ---: |
| Control default session | 286.62 | 102.34 | 46.59 | 105.7 | 95.3 |
| Archive default session | 278.34 | 96.54 | 40.37 | 115.0 | 95.2 |
| Archive default fresh | 257.66 | 313.59 | 268.44 | 179.8 | 163.5 |
| AILANG alongside archive default | 47.11 | 67.28 | 47.44 | 41.0 | 36.6 |
| Control prepared session | 234.21 | 102.26 | 45.71 | 93.0 | 71.6 |
| Archive prepared session | 228.14 | 95.93 | 39.84 | 88.0 | 74.5 |
| Archive prepared fresh | 295.19 | 252.10 | 202.39 | 176.7 | 144.8 |
| AILANG alongside prepared archive | 51.85 | 70.72 | 46.58 | 67.2 | 36.2 |

All 36 session replies matched their corresponding full fresh receipts
byte for byte. Prepared and default receipts agreed within each compiler.
The [prepared setup](contract-startup.md#reproduce) cut 50.20 ms from
the archive's first proof and 20.7 MiB from its leader peak. Both archive
configurations improved first proof and sampled tree peak against the
original 295.34 ms and 196.4 MiB run. The closer paired controls show a
smaller latency improvement. Default tree peak rose 9.3 MiB and prepared
leader peak rose 2.9 MiB. Three rounds and a periodic tree sampler cannot
establish an independent memory saving from packaging alone.

The profiler stages loose modules. It measures worker phases separately
from archive setup. On the first request Z3 import took 71.90 ms by default
and 15.85 ms prepared. Graph creation including identity reads took 128.43
and 72.18 ms respectively. The largest graph or interpreter child in
either profile reached 27.16 MiB by wait4. Every profiled receipt matched
the corresponding archive session. The seven session tests and the
standalone verdict, replay and refusal regression passed.

## Limits

- The archive retains module bytes. Z3 import compiles the installed
  Python bindings when they have no bytecode cache, which raised the worker
  peak from about 76 to 99 MiB in the previous profiles. The
  [prepared environment](contract-startup.md#reproduce) avoids that. Running
  the compiler beside the import can raise the peak of the whole tree.
- A request that arrives after the worker looks at the pipe, or only a prefix
  of one, takes the slower path with the extra inventory. Windows always takes it.
- As before, a tool replaced and restored entirely between two reads
  is not observed.
- AILANG uses a different solver build and does not replay a witness in an
  interpreter. Differences against it cannot be attributed to the language.

## Measure

Build and run [the wall-time comparison](contract-session.md#reproduce) for
the control and archive builds, with the default and the prepared solver
environments. It requires byte-identical fresh and session receipts for the
proved, overflowing and repaired inputs, and prints every sample. Then run
the [profile](contract-startup.md#reproduce) against each `wall.json`.

The profile's `children` list records each graph and interpreter process
with its own `wait4` peak RSS, CPU time and elapsed time. The kernel keeps
that peak, so a short child cannot fall between `ps` samples. The profiler
fails if any child was not measured. Peaks of separate processes occur at
different times. Their sum is an upper bound that also counts shared pages
repeatedly, not a tree measurement. AILANG children are still sampled only.

The raw file retains the slower rounds and complete executable digests.

## Regressions

[The scheduling tests](../../../scripts/graph_review/test_first_proof.py)
need no solver or compiler. They cover blocking waits, the deadline, the
overlap, drift before analysis and both ways to pin a session.
[The session tests](../../../scripts/graph_review/test_compiler_session.py)
cover receipt parity, same-length edits and tool changes, inactivity cleanup
and the 32 request cap with a real compiler and Z3.
