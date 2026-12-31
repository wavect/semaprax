# First proof and repeated checks

The [square edit sequence](contract-session.md) opens a bounded square,
adds an overflowing square, then restores the original. Each SEMAPRAX
session response had to equal the full standalone response byte for byte.
On overflow the runner also required the interpreter to reproduce checked
multiplication failure. All nine default responses matched the corresponding
prepared-environment responses for the same compiler.

The updated standalone command opened the bounded square 20 ms sooner.
The session retained less memory but opened 30 ms later and took longer
to process both edits. Preparing the solver separately reduced the first
session check to 275 ms. It did not recover the edit latency. AILANG
finished sooner on every median. The default session startup regression
remains open in [#3957](https://github.com/wavect/semaprax/issues/3957).

Median wall times in milliseconds and maximum observed RSS in MiB follow.

| Run | Open | Overflow | Repair | Sampled tree | wait4 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Control, fresh | 288.70 | 344.05 | 290.63 | 185.2 | 158.7 |
| Control, session | 298.39 | 121.68 | 64.28 | 176.0 | 163.6 |
| AILANG alongside control | 46.75 | 68.13 | 47.10 | 67.0 | 36.2 |
| Updated, fresh | 268.81 | 329.92 | 288.98 | 174.1 | 159.8 |
| Updated, session | 328.58 | 135.83 | 68.88 | 108.8 | 92.2 |
| AILANG alongside updated | 48.77 | 73.01 | 46.15 | 56.8 | 36.2 |
| Prepared, fresh | 211.64 | 275.67 | 216.08 | 151.5 | 141.5 |
| Prepared, session | 275.34 | 133.10 | 68.96 | 102.9 | 68.5 |
| AILANG alongside prepared | 47.34 | 67.15 | 46.43 | 45.5 | 36.8 |

## Measurement boundaries

The [raw observations](contract-startup-macos.json) include every measured
round and the exploratory runs. The control is the optimized compiler from
`988881a6d2`. The updated build adds this change to `dbf72036f7` and includes
the intervening work on closures, map verification and policy deadlines.
Executable digests identify the builds. Receipts bind the compiler and
bundled sources, so they differ between revisions.

Each row summarizes three [rotated rounds](contract_session.py) on an
Apple M3 Pro running macOS 26.5.1. The control ran first. The default and
prepared environments ran separately. Every round starts a new session.
OS caches remained available. The first request includes program startup,
the next two reuse the loaded worker. Fresh timing includes process exit
with up to 2 ms between exit polls. No edit timing includes a user pause.
The sample is too small to infer an editor-wide speedup.

The AILANG 1.10.0 runs used the network-denied wrapper and Z3 4.12.5
with signed int64 overflow checking described in the
[original experiment](contract-session.md#reproduce). SEMAPRAX used
CPython 3.13.13 and z3-solver 5.5.0.0. AILANG reported a counterexample.
SEMAPRAX also rebuilt and replayed the witness. Those differences in
tools, work and output preclude attributing the gap to a language alone.

Process-tree RSS sums live descendants sampled with `ps` at intervals of
at least 20 ms. Shared pages may count twice and short children can escape
a poll. The second memory figure uses `wait4` rusage for the directly
awaited process. It catches peaks between polls but cannot reconstruct
simultaneous tree memory. Both session maxima cover a whole round.
A separate worker profile uses cumulative `RUSAGE_SELF`, excluding child
processes. None of these methods measures system-wide file cache pressure.

## Where the time goes

One instrumented sequence per configuration, in milliseconds except
for worker peak RSS. Columns through solver check describe opening the
bounded square. Replay is from the subsequent overflow.

| Environment | Worker imports | Z3 import | Solver library reads | Other tool reads | Live compiler | Background copy or hash | Graph | Solver check | Replay | Worker peak MiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Control | 29.14 | 70.89 | 37.57 | 8.17 | 38.84 | — | 20.79 | 0.76 | 54.76 | 168.6 |
| Updated | 28.95 | 70.71 | 38.18 | 8.29 | 27.56 | 111.74 | 21.93 | 0.81 | 83.25 | 97.6 |
| Prepared | 29.33 | 14.94 | 38.12 | 8.55 | 27.72 | 56.49 | 20.87 | 0.79 | 64.10 | 74.2 |

The control holds the compiler in Python memory. The updated binary was
71,281,872 bytes. Moving its snapshot out of the Python heap reduced
worker peak RSS by 71 MiB in this run. On the overflow, live compiler
reads rose from 24.80 to 41.09 ms. The interpreter subprocess inside replay
took 24.21, 44.46 and 24.56 ms respectively. The experiment cannot
separate scheduling noise from real changes in subprocess time.

The [profile](contract_profile.py) runs the matching Python modules in
process with one source sequence. It verifies all three response hashes
against the uninstrumented session. It excludes the launcher, staging,
pipe protocol and Python startup. Some dependencies were already loaded
by the harness. Times are inclusive and overlap. For example, compiling
the graph checks compiler identity, replay builds another graph and the
background snapshot overlaps imports. Adding columns would double-count.

## Reproduce

Use the [optimized build and runner](contract-session.md#reproduce) for
each checkout. Save each run as `wall.json` and keep the Python interpreter
path inside its virtual environment. From the updated checkout, point
`CHECKOUT` and `COMPILER` at the matching source and binary.

```sh
"$PYTHON" -IB benchmarks/cross-language-v1/ailang/contract_profile.py \
  --compiler "$COMPILER" --checkout "$CHECKOUT" --scratch "$SCRATCH" \
  --benchmark wall.json > profile.json
```

For the prepared run only, use a separate trusted copy of the same
environment. Precompile the installed Z3 package once, outside the
timings. The verifier used Python's `-B` option to suppress cache writes. The command below uses a known absolute path to the copied
package. It does not modify the compiler or the original installation.

```sh
"$PREPARED_PYTHON" -I -m compileall -q -j 1 \
  --invalidation-mode checked-hash "$PREPARED_Z3_DIRECTORY"
```

## Experiments retained for comparison

The `before_staging` results used the updated runner with an intermediate
build that wrote the entire snapshot from Python. Its default session
took 423.78 ms to open, versus 298.39 ms in the control. Changing block
sizes to 2, 4 and 8 MiB in the profiler did not recover the lost time.
Keys such as `4-2` mean the second run at 4 MiB. The Mac launcher now
requests a private copy before spawning the worker. On APFS [the copy operation](https://doc.rust-lang.org/std/fs/fn.copy.html)
can share blocks. Allow space for a full copy up to 320 MiB regardless.
The worker unlinks it, hashes the handle and compares every reopened live
compiler through EOF. Other systems use a temporary file written by the
worker. Their performance is unmeasured.

The earlier `exploratory` records came from a development harness that
called the verifier directly on the control executable. They use nanoseconds
and Darwin maximum resident bytes. `initial` and `again` used the original
worker. `stream` rehashed the executable on every read. `checked` includes
first use of the copied environment, followed by `prepared` with that
environment warm. `new` and `new-prepared` overlapped hashing and imports
in memory. `spill` used a temporary file. These prototype numbers helped
choose what to measure. They exclude the full session protocol.
