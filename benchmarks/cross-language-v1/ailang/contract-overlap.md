# Overlap the two identity checks in a proof session

Compared with the preceding optimized build, the default session opened
26.51 ms sooner. Overflow replay took 5.37 ms less and the repair took
6.66 ms less. Sampled tree peak rose by 5.1 MiB. The default opening
still took 7.38 ms longer than the [original session](contract-session.md)
and 255.37 ms longer than AILANG alongside the new build. Only the
prepared environment beat the original opening time. All three default
medians remain slower than AILANG.

See [the later scheduling changes](contract-first-proof.md), which are not
part of these measurements.

The [square edit sequence](contract-session.md) starts with a bounded input,
exposes a checked overflow and restores the original. The session worker
now reads the live executable while the main thread inventories the verifier,
Python, Z3 bindings and loaded solver library. Both finish before the first
request and again before each reply. A failed read or a mismatch ends the
session. The check immediately before compiling each graph is unchanged.
The private macOS snapshot uses a bounded 2 MiB buffer to reduce thread
handoffs during imports. No verdict is reused.

## Session and fresh process measurements

Times are medians in milliseconds across three rotated rounds per lane.
Memory columns show maxima in MiB. The [raw observations](contract-overlap-macos.json)
include every sample, executable identity and worker profile.

| Configuration | First proof | Overflow | Repair | Sampled tree | wait4 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Earlier, session | 329.23 | 134.35 | 69.71 | 107.5 | 91.2 |
| Earlier, fresh | 270.47 | 330.82 | 273.45 | 175.5 | 160.0 |
| Earlier, AILANG | 46.81 | 70.31 | 46.41 | 62.5 | 36.4 |
| Current, session | 302.72 | 128.98 | 63.05 | 112.6 | 94.0 |
| Current, fresh | 271.77 | 329.04 | 278.83 | 180.4 | 160.5 |
| Current, AILANG | 47.35 | 68.15 | 47.49 | 38.0 | 36.2 |
| Prepared, session | 251.41 | 128.00 | 63.02 | 91.5 | 70.6 |
| Prepared, fresh | 255.93 | 271.43 | 213.08 | 158.9 | 141.9 |
| Prepared, AILANG | 47.27 | 67.68 | 47.15 | 67.1 | 36.0 |

The earlier build is the [previously measured compiler](contract-startup.md)
from `d362d9f45b`. The current build is `110f591347` plus this change.
It includes unrelated compiler and proof work between those revisions.
The run measures the combined difference. The prepared lane uses the same
current binary with an ahead-of-time compiled Python environment.
Every session response had to equal its standalone full receipt byte for
byte. All nine current responses also matched the prepared lane.
Identities differ between builds. AILANG 1.10.0 used Z3 4.12.5 with
signed overflow checking. SEMAPRAX used z3-solver 5.5.0.0 and additionally
replayed the overflow. The workloads and tools differ.

## Where the first worker spends time

| Lane | Imports | Z3 import | Background snapshot | Solver library | Graph | Solver checks | Worker peak MiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| control | 29.81 | 70.92 | 111.97 | 38.49 | 22.01 | 0.80 | 96.9 |
| default | 30.20 | 71.34 | 97.33 | 38.61 | 20.72 | 0.85 | 99.4 |
| prepared | 29.59 | 15.59 | 41.83 | 38.81 | 20.91 | 0.81 | 75.8 |

Each profile is one separate instrumented sequence. Durations in
milliseconds overlap. The live compiler check includes waiting for the
background reader. Each first proof has three live compiler and solver
library reads. The repaired proof has two of each. The profiler checks
all three response digests against the corresponding CLI measurements.

Use the [same build flags, commands and host setup](contract-startup.md#reproduce)
and this revision's [profile driver](contract_profile.py). Run the earlier,
current and prepared configurations in order, then their profiles. The
Apple M3 Pro retained OS caches. Process-tree sampling can miss short
children and double-count shared pages. The separate wait4 reading covers
the directly awaited process and cannot reconstruct simultaneous tree
memory. The sample size does not establish a general ranking.
