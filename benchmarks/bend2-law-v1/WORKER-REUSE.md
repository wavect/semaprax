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

## Mac arm64 observations, 27 December 2026

The [complete receipt](evidence/worker-reuse-v1.json) retains all 72
samples. Each of 36 cold processes returned the expected value. All 576
invocations in the 36 started batches returned the same schedule-specific
value. Each row gives the median per invocation in microseconds.

| Schedule | Observation | Serial | Fresh workers | Reused worker |
| --- | --- | ---: | ---: | ---: |
| One split | Cold | 2,941.313 | 3,435.208 | 3,032.521 |
| One split | Started | 0.125 | 24.406 | 33.063 |
| 32 splits | Cold | 2,044.792 | 2,727.062 | 2,186.500 |
| 32 splits | Started | 0.156 | 559.875 | 138.063 |

The first cold launches include outliers up to 367 ms. Their ranges
overlap. The started one-split median grew with reuse. For 32 splits
the median fell about 75%, with one startup and one join per invocation.
Serial was fastest in both started comparisons. The serial time is
consistent with a very small optimized workload. It cannot measure the
cost of 32 general-purpose computations.

Each schedule passed seven untimed settlement cases plus the mixed-depth
sequence. The latter made six dispatches and completed one join. These
observations qualify only the pinned prototype. No runtime policy changed.

## Standalone compiler follow-up

[Issue #3501](https://github.com/wavect/semaprax/issues/3501) brought
reuse to the ordinary standalone native entry. The first pair still joins
a fresh worker. The second can start a worker for all remaining pairs in
the invocation. See the [matched timing and failure checks](../../docs/SCOPED-PAIR-V1.md#repeated-pair-timing)
for this policy. The earlier prototype above reused the first worker.
