# Reading a field and returning through a deep call stack

The [comparison plan](../landscape/README.md#execution-and-memory)
asks how record width affects scans and how a checked sum behaves near
two limits. These local SEMAPRAX measurements use `d11dc5b2c` for the
original studies and compare it with `95ff47da4` for #3197. They do
not measure LLMLang or ilo.

## Reading one field from a sorted map (#3190)

For an immutable scan of a `Map<i64, R>` where `R` owns text, read
a scalar field through a key when the other fields are large.

```spx
for k in m.keys() {
    h = (h * 257 + m[k].hot) % 1000000007;
}
```

The alternative `for r in m.values()` binds each whole row, so reading
`r.hot` also copies the cold text. Lookup by key does extra index work
and can be a poor trade for small rows. Keep value iteration when you
need a snapshot, especially if the body changes the source map. Copying
a row can also fail for lack of memory. This example changes the source
pattern explicitly and preserves the language's existing copy behavior.

The [fixture](scan_source.py) inserts keys 64 down to 1, visits the
map 64 times in sorted order, changes the hot field of key 1 from 1
to 65, then repeats the 64 passes. Each record contains four signed
integers and one ASCII string. An independent weighted sum of sorted
ranks gives 309233760 before the update and 503716471 after. The
[driver](scan_cost.py) checks every pass, including the ones used for
timings. All four programs returned 913915825 across 8,192 row visits
each. Each checked program also survived a canonical round trip with
the same graph.

| Cold bytes per row | Iteration | Allocations / frees | Bytes requested | Peak live bytes | Median for 128 passes | Million rows/s |
| ---: | --- | ---: | ---: | ---: | ---: | ---: |
| 16 | Values | 8,192 / 8,192 | 204,800 | 25 | 341 µs | 24.0 |
| 16 | Keys | 0 / 0 | 0 | 0 | 297 µs | 27.6 |
| 16,384 | Values | 8,192 / 8,192 | 134,291,456 | 16,393 | 2,929 µs | 2.8 |
| 16,384 | Keys | 0 / 0 | 0 | 0 | 241 µs | 34.0 |

The [record](scan-cost.json) contains all samples, tool versions and
source hashes. Apple Clang 21 compiled the emitted C at `-O2` on arm64
macOS. The [driver](scan_driver.c) brackets only calls to `scan.pass`.
It excludes construction, the update and final map destruction.
The allocation build counts bytes requested from malloc and calloc
inside a scan and checks that every such allocation is freed before
return. The peak excludes the existing map, stack, allocator overhead
and all other process memory. Any resize inside a scan aborts the probe.

Separate builds without allocator hooks sum elapsed monotonic time
over 128 calls, including clock overhead. After a warmup per shape,
seven launches per shape alternate which runs first in each pair.
There is substantial variation between launches, especially relative
to the small difference for short strings. On 16 KiB strings the
ratio of medians was 12.2 on this machine. Other sizes, key types,
drivers and targets can change the trade.

## Reusing a successful search (#3197)

The [second study](scan-searches.json) keeps the source identical.
Both compilers emit C for the key scan above with 16 cold bytes per
row. On a hit, the new emitter can use the position found in the
condition for the immediately following read. It requires the same
direct map and key bindings, i64 keys and values, no intervening
statements and a literal zero fallback. Misses retain the original
branch. Reading a record by value can still require a fallible copy.

| SEMAPRAX | Visits | Searches | Median per 128 passes | Range |
| --- | ---: | ---: | ---: | ---: |
| `d11dc5b2c` | 8,192 | 16,384 | 287 µs | 206–637 µs |
| `95ff47da4` | 8,192 | 8,192 | 183 µs | 131–335 µs |

The [driver](scan_searches.py) checks both phase results and the
913915825 checksum. It counts calls inside the search helper and
rejects any scan allocation. Separate Apple Clang 21 builds at
`-O2` omit those counters and allocation hooks. On this arm64 Mac,
the median fell by 36% across seven alternating pairs after one warmup
each. In the second pair the new program took 296 µs against 206 µs.
These short timings vary substantially. The halved search count applies
to this all-hit workload. It gives no timing bound for misses or other
maps.

## Signed sum near the depth boundary (#3189)

The [seeded function](seeded_sum.spx) recurs to zero and adds on
the way back. For nonnegative `n`, direct entry needs `n + 1` frames.
Calling through `main` needs one more. If depth permits, the result
is the seed plus `n(n + 1)/2`, until addition overflows.

Let M be the maximum signed 64-bit integer and B be M minus 32,385.
The [record](seeded-sum.json) distinguishes the two status domains,
both of which use code 1.

| n | Seed | Direct Web export | Through main, interpreter and native |
| ---: | --- | --- | --- |
| 254 | B | M | M |
| 254 | B + 1 | Addition overflow on the last add | Addition overflow |
| 254 | M | Addition overflow on the first add | Addition overflow |
| 255 | B | Addition overflow | Call depth exceeded |
| 255 | M − 32,640 | M | Untested |
| 255 | M − 32,639 | Addition overflow | Untested |
| 255 | M | Addition overflow | Untested |
| 256 | M | Call depth exceeded | Untested |

The position of overflow follows from the recurrence. The status
itself records the operation, without an addition index. Each of the
six failing direct calls was followed on the same instance by
`sum(255, 0)`, which returned 32640 every time. The driver checks
the entire ordered reply and both digests. Native executables exited
71 for arithmetic failure and 73 for depth refusal, with empty
stdout. No recursion speed or general termination claim follows.

## Timing the direct Web export (#3200)

The [timing record](seeded-time.json) uses the debug compiler from
`95ff47da4` on arm64 macOS 26.5.1 with Python 3.15.2 and Node 24.15.0.
The [driver](seeded_time.py) built a Web package exporting `lib.down`
once in 460.040 ms, including the compiler process, file I/O and exit.
The recorded compiler version reports a null commit. The record pins
the executable, drivers, source and generated package by digest.

Every timed call used 255 and M − 32,640 and returned M. Before timing
the [Node driver](seeded_time.mjs) checked that result, arithmetic
overflow with one more seed unit, depth refusal at 256 with seed M,
and recovery to 32,640 on the same instance. Each series discarded
one warmup and retained seven samples.

| Timed work | Median elapsed |
| --- | ---: |
| New Node process, one successful call | 63.599 ms |
| `WebAssembly.compile(bytes)` | 19.667 µs |
| `WebAssembly.instantiate(module, imports)` | 7.500 µs |
| 128 checked calls on one existing instance | 154.417 µs |

The fresh process includes startup, request and package reads, binding
load, package authentication, setup, one call, output and exit. The two
WebAssembly API intervals use bytes the engine has already seen and
may benefit from caching. Instantiation uses the generated runtime's
imports captured outside the clocks. The direct export check runs
after the instantiation timer stops. These intervals cannot be added
to reconstruct startup.

The reused batch includes JavaScript binding dispatch and every result
check. Its median works out to about 1.21 µs per call, with whole batches
ranging from 109.792 to 417.083 µs. This describes one successful input
and runtime. It does not isolate recursion cost or time failing calls,
native execution, the interpreter or another language.

## Reproduce

From the repository root, set `SPX` to an absolute compiler path and
`SCRATCH` to a private absolute temporary directory. The numeric
driver uses Python 3.11 or later, Node and the native toolchain.

```sh
t=benchmarks/cross-language-v1/ailangcore
python3 -IB "$t/seeded_sum.py" --compiler "$SPX" --scratch "$SCRATCH" > "$SCRATCH/seeded-sum.json"
```

For the separate Web timings, use the same paths and a trusted Node
installation on `PATH`. The timing driver also accepts `--node` with an
absolute executable path.

```sh
python3 -IB "$t/seeded_time.py" --compiler "$SPX" --scratch "$SCRATCH" > "$SCRATCH/seeded-time.json"
```

For scans, use an existing matching debug library. Set `DEPS` to its
absolute Cargo dependencies directory and `RLIB` to the exact
`libsemaprax-*.rlib` from that build. The capture helper checks the
source and uses the ordinary C emitter. The measurement requires Clang,
a POSIX monotonic clock and the native declaration naming used here.
Keep temporary files on the same volume.

```sh
export TMPDIR="$SCRATCH"
rustc --edition 2021 -L "dependency=$DEPS" --extern "semaprax=$RLIB" "$t/scan_capture.rs" -o "$SCRATCH/emit"
python3 -IB "$t/scan_cost.py" --emit "$SCRATCH/emit" --scratch "$SCRATCH" > "$SCRATCH/scan-cost.json"
```

For #3197, link the same capture helper separately with each revision's
library as above. Set `BEFORE` and `AFTER` to the absolute paths of the
two resulting binaries.

```sh
python3 -IB "$t/scan_searches.py" --before "$BEFORE" --after "$AFTER" \
  --scratch "$SCRATCH" > "$SCRATCH/scan-searches.json"
```
