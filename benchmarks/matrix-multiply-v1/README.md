# Checked matrix multiply v1

## Local measurements for #3866

On 1 January 2027 the four-column kernel reduced estimated warm native wall
time on each measured shape. On Node Wasm the square product took longer.
The caller selects the kernel. There is no automatic switch based on timing.

These are two repetitions per arm, subtracting the median time for one
round from the median for three and dividing by two. Peak RSS is the median
sampled process peak for the three-round arm in MiB, including runtime
overhead. The interpreter difference is smaller than the variation between
runs. Its small case establishes correctness only.

| Target and receipt | Rows × inner × columns | Scalar ms | Blocked ms | Scalar peak | Blocked peak |
| --- | --- | ---: | ---: | ---: | ---: |
| [native](native-local.json) | 129 × 131 × 127 | 10.10 | 6.48 | 1.78 | 1.78 |
| [native](native-local.json) | 200 × 520 × 64 | 30.11 | 19.96 | 2.55 | 2.55 |
| [native](native-local.json) | 320 × 320 × 320 | 150.82 | 97.45 | 3.72 | 3.72 |
| [wasm](wasm-local.json) | 129 × 131 × 127 | 7.42 | 2.66 | 52.25 | 52.64 |
| [wasm](wasm-local.json) | 200 × 520 × 64 | 17.04 | 10.94 | 53.06 | 53.41 |
| [wasm](wasm-local.json) | 320 × 320 × 320 | 65.62 | 78.10 | 54.02 | 54.57 |
| [interpreter](interpreter-local.json) | 17 × 19 × 13 | 1.48 | 0.48 | 66.92 | 66.91 |

Apple M3 Pro, macOS 26.5.1 arm64, SEMAPRAX 0.15.0 development build
with workflow profiling enabled, Apple Clang 21.0.0 (2100.1.1.101),
C11 with `-O2` in the checkout, Node v24.15.0 with default flags.
Each linked receipt records the compiler and input digests, tool details,
control outcomes and wall samples. The recorded tree identifies the build
inputs before source formatting and runner changes. Each backend passed
the empty shapes, non-tile, fallback and competing overflow controls.
The interpreter used only the small timing shape.

## Kernels

[`matrix.spx`](matrix.spx) holds two checked `i64` kernels over the same flat,
row-major `Vec<i64>` inputs:

- **scalar**: one result cell at a time, in row order.
- **blocked**: four result columns share one pass over the inner dimension, and
  leftover columns use the scalar loop. It is register tiling written in
  ordinary source. It is not SIMD, and the suite does not inspect whether clang
  or the Wasm engine vectorizes either kernel.

Arithmetic and vector indexes stay checked in both.

## Same failure, or no tiling

A tile interleaves four cells, so an overflow could be reported from a later
cell than in row order. Before tiling, the blocked kernel scans both inputs and
requires `inner * peak(left) * peak(right)` to fit in `i64`. This bounds every
product and partial sum, so no arithmetic failure is left to reorder. Otherwise
it runs the scalar kernel. The scan is part of every blocked timing.

The `first-failure` control has an addition overflow in cell (0, 0) and an
earlier-reached multiplication overflow in cell (0, 1). Both kernels must report
the addition. `wide-fallback` exceeds the bound without overflowing and must
report the fallback path.

## Run

With an already built compiler, the focused test uses small inputs only:

```sh
TMPDIR="/Volumes/Extreme SSD/Semaprax/tmp" SEMAPRAX=target/release/semaprax \
  python3 benchmarks/matrix-multiply-v1/test_measure.py
```

Add `SEMAPRAX_MATRIX_TARGETS=native,wasm,interpreter` for the other targets.
Without `SEMAPRAX`, the program test is skipped and only the runner is tested.

A lean native smoke builds one benchmark artifact and runs the controls and a
small workload. The scratch parent and output parent must already exist:

```sh
python3 benchmarks/matrix-multiply-v1/measure.py \
  --semaprax target/release/semaprax --commit "$(git rev-parse HEAD)" \
  --profile release --target native --quick --rounds 2 --repetitions 1 \
  --scratch "/Volumes/Extreme SSD/Semaprax/tmp" \
  --output "/Volumes/Extreme SSD/Semaprax/tmp/matrix-smoke.json"
```

For a practical native measurement, omit `--quick` and use the default five
rounds and three repetitions. The broader measurement is:

```sh
python3 benchmarks/matrix-multiply-v1/measure.py \
  --semaprax target/release/semaprax --commit "$(git rev-parse HEAD)" \
  --profile release --target native --target wasm --target interpreter \
  --scratch "/Volumes/Extreme SSD/Semaprax/tmp" \
  --output "/Volumes/Extreme SSD/Semaprax/tmp/matrix-results.json"
```

An existing output file is refused. Scratch defaults to the output directory;
compiler subprocesses also receive that temporary directory as `TMPDIR`.

| Workload | Shape | Left, right elements | Targets |
| --- | --- | --- | --- |
| `square-320` | 320 × 320 × 320 | 102,400 and 102,400 | native, wasm |
| `rectangular` | 200 × 520 × 64 | 104,000 and 33,280 | native, wasm |
| `non-tile` | 129 × 131 × 127 | 16,899 and 16,637 | native, wasm |
| `small` | 17 × 19 × 13 | 323 and 247 | interpreter; all with `--quick` |

## What a number means

- Each target is built once. Both kernels and all shapes run from that artifact.
  The interpreter has no artifact and checks the source in every process.
- Every run must match a checksum computed independently in Python. One untimed
  run per workload also compares all result cells of the two kernels. Any
  disagreement stops the measurement without an output file.
- A warm round is `(median of N rounds - median of 1 round) / (N - 1)`. This
  estimates and subtracts startup and input generation, but keeps result allocation and the
  checksum. On Wasm it can still include engine tier-up.
- `scalar_over_blocked` is the ratio of warm wall times. It is `null` when noise
  makes either difference nonpositive.
- The record holds compiler, source and artifact digests, tool versions, load
  averages, peak memory and all wall samples. Every sample rechecks its actual
  executable digest. Wasm samples also recheck the module and generated loader.
  The compiler revision and build profile are caller-supplied, unverified claims.
  The reported clang version is obtained separately after the build, and the
  native flags are read from this checkout; neither proves which clang or flags
  the compiler actually used. Build the compiler from the stated revision and
  retain independent build evidence if those facts matter to a comparison.

## Limits

- Each process has a 60 second and 1,024 MiB limit by default. A watcher samples
  the main process every 0.25 seconds, so a short memory spike is found only
  after exit. Memory of a compiler's child processes is not sampled live. Each
  stdout and stderr is capped at 65,536 bytes, sampled at the same interval
  and checked after exit; transient disk writes can overshoot that cap.
- The program accepts dimensions up to 4,096, matrices up to 262,144 elements,
  64 rounds and 1,000,000,000 multiplications in total.
- The runner needs a Unix host with `ps`; `wasm` also needs Node.
- The interpreter measures the small shape only. Its ratio says nothing about
  the other targets or larger inputs, and results do not transfer between hosts.
