# Bounded expansion and ordered aggregation

Local measurements on Apple silicon with the changes for #4075 and #4082
at `dd362adf75`. For the optimized version see [capacity checks](#capacity-checks).
These compare two SEMAPRAX implementations of each
workload. No AILANG executable was timed.

[AILANG takeFlatMap](https://github.com/sunholo-data/ailang/blob/3758df99eab3f65d2007e5517a52a3962e86d8c4/std/list.ail#L289-L298)
accepts a generic list producer. Its largest group can exceed the requested
prefix. [SEMAPRAX expansion](../../../../docs/STANDARD-LIBRARY-V1.md#expand-a-prefix-without-materializing-groups)
uses two pure scalar callbacks. The helper and the loop each visit three
groups and emit exactly 64 elements from widths 0, 2 and 2^63 − 1. Both
check every value and skip a final producer that would fail.

[AILANG fromListWith](https://github.com/sunholo-data/ailang/blob/3758df99eab3f65d2007e5517a52a3962e86d8c4/std/map.ail#L100-L116)
combines duplicates in input order. The [ordered map example](../../../../examples/ordered-aggregation/README.md)
checks distinct-key capacity before the first callback. The comparison loop
assumes valid inputs and skips that preflight. Each program builds its input,
adds repeated values and checks every sorted key and total. D counts distinct
keys and R counts additional rows cycling through those keys.

| Workload | Route | Interpreter steps | Interpreter peak B | Native peak B | Native key comparisons | Wasm arena B |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Prefix | Helper | 3,734 | 539,604 | 544 | 0 | 1,088 |
| Prefix | Loop | 4,102 | 539,908 | 544 | 0 | 1,088 |
| D8 R8 | Helper | 1,773 | 74,728 | 480 | 188 | 1,440 |
| D8 R8 | Loop | 1,288 | 74,728 | 480 | 128 | 1,440 |
| D8 R64 | Helper | 6,421 | 547,028 | 1,376 | 1,112 | 2,976 |
| D8 R64 | Loop | 4,760 | 546,600 | 1,376 | 828 | 2,976 |
| D64 R8 | Helper | 8,773 | 74,728 | 2,784 | 1,114 | 10,272 |
| D64 R8 | Loop | 6,496 | 74,728 | 2,784 | 617 | 10,272 |
| D64 R64 | Helper | 13,421 | 568,532 | 3,680 | 2,731 | 12,320 |
| D64 R64 | Loop | 9,968 | 568,104 | 3,680 | 1,842 | 12,320 |

The prefix helper used 368 fewer interpreter steps. Map preflight cost
about 35–38% more steps and 34–81% more native comparisons. Preflight
storage is released before aggregation. Each pair had the same native peak
and Wasm arena growth on these inputs.

## Repeat the comparison

Use an existing locked SEMAPRAX debug build. Set `SPX` to its absolute CLI
path, `RLIB` to the corresponding libsemaprax-*.rlib, and `TMPDIR` to a
private scratch directory. From the repository root with rustc, a C11
compiler, Python 3 and Node installed, run

```sh
study=benchmarks/cross-language-v1/ailang/collections
export CAPTURE="$TMPDIR/capture"
rustc --edition 2021 -C debuginfo=0 -L "dependency=$(dirname "$RLIB")" \
    --extern "semaprax=$RLIB" "$study/capture.rs" -o "$CAPTURE"
python3 -IB "$study/measure.py"
```

Set `CASE=flat` or `CASE=map-helper-8-8` for a prefix of case names.
Each row ends in two host-only counters for peak map rows and comparison
calls. Both remained zero because [module maps](../../../../src/wasm/aggregate/map_memory.txt)
handled these inputs. The Wasm key comparison count is unknown.

- Interpreter peak is the maximum increase in live allocation requests over
  a warm baseline in a dedicated process, including interpreter workers,
  validation and bookkeeping. Rust's default allocator wrapper counts both
  buffers during reallocation. Scheduling can change this number.
- Native peak counts live C allocation requests. Reallocation replaces the
  previous charge. The driver requires zero live requests on return. A
  private instrumentation pass counts calls to the integer key comparator.
- Web uses a fresh instance, checks the unmodified host, then reads the
  monotone Wasm allocator cursor through a private copy of that host.
  Arena growth includes headers, size-class rounding and freed space.
  The probe rejects host vector fallback. This measures neither the
  JavaScript heap nor total reserved memory.

Compare byte counts within each column only. These are instrumented
workloads, with no inference about general speed or process memory.

## Capacity checks

Run `python3 -IB "$study/preflight.py"` with the same environment and
the Git object for `dd362adf75` available. The probe reads the original
module from that commit and checks both versions with the same tools.
Every row builds 64 input keys. Validation rows omit value construction
and aggregation. They include input setup, which takes the same work in
both versions. The final three rows include value construction, aggregation
and verification of every output. The loop assumes valid inputs.

| Workload | Version | Interpreter steps | Interpreter peak B | Native peak B | Native key comparisons | Wasm arena B |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 64 keys, 64 slots | Before | 3,185 | 74,632 | 2,144 | 441 | 9,248 |
| 64 keys, 64 slots | After | 1,132 | 55,936 | 512 | 0 | 1,024 |
| 8 repeating keys, 8 slots | Before | 2,513 | 74,632 | 736 | 252 | 1,952 |
| 8 repeating keys, 8 slots | After | 2,516 | 55,936 | 736 | 252 | 1,952 |
| 64 keys, 8 slots | Before | 2,961 | 74,632 | 736 | 252 | 1,952 |
| 64 keys, 8 slots | After | 1,414 | 55,936 | 736 | 32 | 1,952 |
| Full build, 64 keys | Before | 8,109 | 74,728 | 2,656 | 882 | 10,272 |
| Full build, 64 keys | After | 6,056 | 56,032 | 2,656 | 441 | 10,272 |
| Full build, 64 keys | Loop | 6,000 | 66,200 | 2,656 | 441 | 10,272 |

Capacity at least equal to the row count proves all keys fit, even if every
key is distinct. The complete 64-key build used 25% fewer interpreter steps
and half as many native key comparisons. The native peak for that build
stayed the same because the output map still has to exist. When only eight
keys fit, the ninth distinct key proves failure. Further keys cannot alter
that status. The valid duplicate-heavy case still needs a complete scan
and paid three additional interpreter steps. Interpreter peak includes
execution bookkeeping and can vary independently of the collection data.
