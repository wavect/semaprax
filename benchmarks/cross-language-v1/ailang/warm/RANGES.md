# Folding an integer range without intermediate vectors

For the [list workload](SUSTAINED.md), the bundled eager pipeline took
29.13 µs per call. The same calculation with `std.list.fold_range` took
2.50 µs, close to the handwritten loop at 2.27 µs. The direct fold
executable was 20,224 bytes smaller than the bundled eager executable.
All 84 batch sums matched. See the [raw results](ranges-macos.json).

```semaprax
use function @id("std.list.fold_range") from std.list as fold_range;

@id("consumer.step")
fn step(total: i64, item: i64) -> i64 {
    let value = item + 1;
    if value % 2 == 0 { total + value } else { total }
}

@id("consumer.pipeline")
fn pipeline(n: i64) -> i64 {
    fold_range(0, n, 0, step)
}
```

This single pass works here because all the operations succeed on the
chosen data. It avoids constructing three vectors per call. The eager
[standard functions](../../../../std/list/src/list.spx) reserve the input
length for the range, mapped values and filtered output. Across 448 calls
that requests 1,344 vector capacities totaling 46,443,264 bytes of i64
slots. These are source-level requests. They give neither allocator call
counts nor peak live memory. The direct fold requests none of those
vectors. Traversal count and callback structure change too.

## Matched native runs

| Implementation | First launch ms | First process µs/call | Repeat processes µs/call | Median µs/call | Binary bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Bundled range, map, filter, fold | 307.31 | 56.38 | 29.13, 25.10 | 29.13 | 57,176 |
| Bundled fold_range | 300.07 | 3.85 | 2.50, 1.39 | 2.50 | 36,952 |
| Handwritten single loop | 276.95 | 3.84 | 2.27, 1.61 | 2.27 | 36,888 |
| Local eager helpers | 286.90 | 59.84 | 35.49, 27.19 | 35.49 | 56,072 |

The [runner](ranges.py) uses the bundled consumer's project manifest
and the same compiler for all four builds. Local eager helpers use a
single file. The compiler incorporates the library change accompanying
this report. Measurements used an Apple M3 Pro, macOS 26.5.1 and Apple
Clang 21.0.0. The order rotates left by one each round. Each process
runs the same 448 seeds as the [sustained comparison](SUSTAINED.md#protocol).
The first batch of 64 warms up the process, followed by 384 timed calls.
First launch ends at the ready line. Repeated process times varied
enough that the differences between the two eager approaches or the two
single-pass approaches are inconclusive. The eager and single-pass
intervals remained separate across all samples. The previous AILANG
results use the eager algorithm, so this is a within-SEMAPRAX comparison.

## Failure order

A compiler cannot generally combine these eager stages. In the
[eager-failure case](../pipeline/check.py), mapping item 1 overflows.
Starting the filter early on the mapped value of item 0 would divide
by zero before the overflow. The eager pipeline still reports overflow
on interpreter, native and WebAssembly. The direct fold also stops at
its first failing item. It rejects 16,777,217 items before calling a
callback that would fail immediately.

From the repository root, with the compiler built from this change,
Python 3.11 or later, Node 24, and private storage for generated files,
run each command separately.

```sh
dir=benchmarks/cross-language-v1/ailang
export TMPDIR="$SSD_SCRATCH"
python3 -IB "$dir/pipeline/check.py" --compiler "$SPX" --fold-range-only
base=$(mktemp -d "$SSD_SCRATCH/ranges.XXXXXXXX")
python3 -IB "$dir/warm/ranges.py" --compiler "$SPX" --out "$base/work" > "$base/results.json"
```
