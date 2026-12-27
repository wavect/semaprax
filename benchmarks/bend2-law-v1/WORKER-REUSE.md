# Invocation-local worker trial (#3397)

Run in a trusted local environment on the original Mac with a read-only
#3391 archive, the recorded Clang and an empty disposable directory.

```sh
python3 -IB benchmarks/bend2-law-v1/worker_reuse.py \
  --archive "$archive" --scratch "$empty" --clang /usr/bin/clang > "$report"
```

The driver pins the full [receipt](evidence/active-pair-v1.json), source,
translation units, executable images, flags and toolchain. It copies the
four original cold executables into scratch. Ten direct Clang invocations
build the remaining arms one at a time with the original options and new
input/output paths. The original source and compiler stay unchanged.

Each schedule has three arms. `plain` is the serial expression. `fresh`
uses the compiler's ordinary per-pair worker. `reuse` starts lazily and
sends at most one right call at a time. The owner waits even on failure,
then uses the original status selection and publication logic. It joins
once before returning from the generated entry on success or error. Failed
creation destroys synchronization state and selects serial execution for
the rest of that invocation. Broken synchronization is fatal. The prototype
assumes the two pinned, non-nesting, synchronous POSIX units, with no
cancellation, escaping scope, concurrent submitters or host reentry.

Untimed control builds record the leaf argument sequence, incoming depth,
nonce, thread separation, status arena and completion counts. Fault mask
bits 1 and 2 inject distinct left and right arithmetic statuses on the last
pair. The result sentinel must survive failure, even when a left temporary
was already written. A separate six-job sequence changes depth on one
worker, reaches the real call limit and recovers. Startup refusal simulates
a failed create before dispatch. No control binary enters either timing arm.

Each phase visits all six orders once, retaining every sample. Cold samples
include fresh process launch, execution, output and collection. Started
samples measure a monotonic interval around 16 complete invocations inside
one process, including each context, lazy startup and join, excluding
printing. All results are checked. Raw started samples are batch nanoseconds.
The summary divides by 16. Even the once-only schedule pays the full worker
lifecycle. These private timings cannot establish a general speedup, isolate
thread launch cost or exclude optimizer simplification of the closed inputs.
