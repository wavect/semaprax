# Recursive split workers

The [tree](inputs.py) has 16 leaves. Each starts from its heap index and
updates a U32 residue by multiplying by 31 and adding the square of the
decremented count. The parent combines three times the left result plus
the right, modulo 2³². All intermediate SEMAPRAX values fit in i64. Bend
uses wrapping U32 operations. A separate Python sum checks every launch.
The uneven case gives the leftmost leaf eight times the usual work.

## Local measurements

[All samples](macos-arm64.json) came from an 11-core arm64 Mac with
Apple Clang 21.0.0, C11, pthreads and `-O3` for all three generated
programs. [Bend](https://github.com/bendlang/bend/tree/6dda2093ab084e21529e1906b3d0e55b8b5ebe50)
ran with `BENDRTS="--threads N --gpu off"`. The sequential program uses
ordinary checked recursive calls without task scopes. The driver refuses
an affine shortcut or a missing split dispatch.

Median elapsed milliseconds over three rotating rounds per phase follow.
Each cell gives **first launch of a fresh copy / repeat launch**.
Both start a process, create any pool, print and exit. Disk caches were
left intact. Copying is outside the measurement. Cold launch costs dominate
these short tasks and vary substantially. There is no persistent pool here.

| Program | Balanced 1,000 | Balanced 500,000 | Uneven 200,000 |
|---|---:|---:|---:|
| Sequential | 150.38 / 1.88 | 195.60 / 15.17 | 172.12 / 9.27 |
| Split 1 | 146.60 / 2.19 | 190.99 / 15.50 | 174.80 / 9.27 |
| Split 2 | 138.96 / 2.03 | 164.25 / 8.77 | 166.76 / 6.75 |
| Split 4 | 149.53 / 2.12 | 160.39 / 5.75 | 165.16 / 5.64 |
| Bend 1 | 166.97 / 2.15 | 191.57 / 13.94 | 175.87 / 8.99 |
| Bend 2 | 145.95 / 2.17 | 173.86 / 8.23 | 150.31 / 6.73 |
| Bend 4 | 149.28 / 2.33 | 149.53 / 6.37 | 157.53 / 6.07 |

At 1,000 steps sequential won on repeat launches. At 500,000, two and
four split workers beat sequential, with a 2.64× speedup
at four workers. These two sizes only bracket the crossover. One split
worker never improved the repeat median. Bend beat the split at one
and two workers on both larger workloads and won the four-worker cold
medians there. The split won both larger four-worker repeat medians.
Three rounds on one machine cannot establish a general ranking.

Separate probes observed zero, one and three helper starts respectively
in **both** pools for each workload. Counts include the caller in the
table and exclude Bend I/O helpers. These counts establish pool sizes,
not core occupancy. In the larger balanced case the maximum RSS was
1,376,256 bytes sequential, 1,474,560 for Split 4 and 1,785,856 for
Bend 4. Clang's largest static frames were 1,552, 2,176 and 8,368
bytes respectively. The split handoff frame used 1,504 bytes. These
are per-function estimates. They do not measure peak stack depth or
Bend's separate evaluation storage. Each split helper requests 1 MiB.

## Reproduce

Use the built compiler, a clean pinned Bend checkout, Bun (1.2.5 here),
Clang and an empty scratch directory. The driver emits JSON to stdout.

```sh
python3 -IB benchmarks/native-split-v1/measure.py \
  --compiler "$SPX" --clang "$CLANG" --bun "$BUN" \
  --bend "$BEND_CHECKOUT" --scratch "$SCRATCH"
```

[The C harness](split_test.c) includes the runtime directly. Its rendezvous
forces simultaneous leaves and its counters track calls, cleanup and joins
against a serial reference. It exercises nested failures, skew, cutoff,
trace fallback, thread-start refusal and partial startup. Timeouts bound
stalled rendezvous. No timing ratio decides success.

```sh
for w in 1 2 4; do
  for f in 1 4; do
    "$CLANG" -std=c11 -O2 -Wall -Wextra -Werror -pthread \
      -DSPX_TASK_WORKERS="$w" -DSPX_SPLIT_FRONTIER="$f" \
      benchmarks/native-split-v1/split_test.c -o "$SCRATCH/check"
    "$SCRATCH/check" || exit 1
  done
done
```

The compiler checks live in `tests/language/printing_web/native_task_graph.rs`.
Run the `printing_web::native_task_graph::` filter in the language harness
with `SPX_REQUIRE_CLANG=1 SPX_REQUIRE_NODE=1`.
