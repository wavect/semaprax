# Remove repeated reads and polling from the first proof

Status: implemented, **not yet measured**. The numbers quoted here come from
the [previous run](contract-overlap.md) and explain the choice of changes.
Do not cite a speedup until the comparison below has been run and its raw
samples are committed. [#3957](https://github.com/wavect/semaprax/issues/3957)
stays open until then.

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

## Limits

- Memory is not reduced by this change. Z3 import compiles the installed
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
the parent commit and this one, with the default and the prepared solver
environments. It requires byte-identical fresh and session receipts for the
proved, overflowing and repaired inputs, and prints every sample. Then run
the [profile](contract-startup.md#reproduce) against each `wall.json`.

The profile's `children` list records each graph and interpreter process
with its own `wait4` peak RSS, CPU time and elapsed time. The kernel keeps
that peak, so a short child cannot fall between `ps` samples. The profiler
fails if any child was not measured. Peaks of separate processes occur at
different times. Their sum is an upper bound that also counts shared pages
repeatedly, not a tree measurement. AILANG children are still sampled only.

Commit all rounds, including slower ones, and report the medians of
each lane alongside executable digests.

## Regressions

[The scheduling tests](../../../scripts/graph_review/test_first_proof.py)
need no solver or compiler. They cover blocking waits, the deadline, the
overlap, drift before analysis and both ways to pin a session.
[The session tests](../../../scripts/graph_review/test_compiler_session.py)
cover receipt parity, same-length edits and tool changes, inactivity cleanup
and the 32 request cap with a real compiler and Z3.
