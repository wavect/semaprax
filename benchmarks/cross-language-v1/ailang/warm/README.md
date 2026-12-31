# Startup and repeated application work

On one Apple M3 Pro the new SEMAPRAX binaries took **312–329 ms** to
print `ready` on first launch. The installed AILANG executable took
**43–55 ms** on its first observed run of each source. Subsequent
launches and repeated calls in these programs favored native execution.
[Issue 3914](https://github.com/wavect/semaprax/issues/3914) tracks the
first-launch delay. A [separate Clang control](LAUNCH.md) reproduced
the delay before entering main.

See [the longer trial](SUSTAINED.md) for all four AILANG compilation
settings and the much narrower gap after 64 warm-up calls.

## Local observations

[Raw samples, hashes and expected results](local-macos.json) for
[SEMAPRAX 75143e220d](https://github.com/wavect/semaprax/commit/75143e220d)
and [AILANG v1.10.0](https://github.com/sunholo-data/ailang/tree/819838b64e6dfe24e0d2aeba010c2f64966ff70c).
All 18 timed processes produced the exact marker and all 126 decimal
answers matched the Python oracle. Three additional untimed runs with
`--strict-bytecode` also matched. The default AILANG command allows fallback.

| Workload | Engine | Build ms | First launch ms | Median launch ms | First call µs | Repeated call µs | Peak MiB |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Unicode fields | native | 570.2 | 329.3 | 2.42 | 197.6 | 195.8 | 1.55 |
| Unicode fields | AILANG | included in launch | 55.4 | 20.86 | 2,140.9 | 1,847.3 | 48.56 |
| Record validation | native | 167.7 | 312.8 | 2.44 | unavailable | 9.1 | 1.33 |
| Record validation | AILANG | included in launch | 43.4 | 21.30 | 2,139.8 | 1,329.2 | 55.17 |
| List pipeline | native | 235.2 | 311.6 | 2.49 | 26.5 | 33.5 | 1.55 |
| List pipeline | AILANG | included in launch | 47.0 | 21.26 | 215.4 | 292.2 | 50.44 |

The native build column times one invocation of the debug compiler's
`build --target native` per fixture. AILANG's `run` includes the frontend
in the launch interval. There is no separate AILANG build sample. Each
launch runs through arrival of the first marker at a pipe. The median
includes the first launch. The machine was already running, the tools
were installed, and caches were left intact. Native binaries were new.
A fresh checkout or reboot can give different results.

The first call uses seed 0. For each process, the repeated interval runs
from arrival of result 0 through arrival of result 6, divided by six.
The table reports medians across three processes per engine per program.
Order alternates, starting with native. A shared read for the marker
and result 0 makes the first call unavailable and launch an upper bound
for native records. A shared read for results 0 and 1 excludes that
repeated interval. All 18 repeated intervals were usable. Raw timestamps
show substantial variation within a process, especially for AILANG
records and lists. These values include output, scheduling, buffering
and any runtime optimization. They cannot establish steady-state
throughput or a general language ranking. Peak memory is the maximum
direct child RSS returned by wait4, excluding build tools and the observer.

## Matched tasks

- Scan 4,096 plus seed copies of `aé|日🙂|z\n`. Count fields by visiting
  Unicode scalars and counting pipes and newlines. The oracle splits rows.
- Build 8,192 plus seed rows from the index. Sum quantity times price
  for enabled rows with quantity 1 through 100 and price at least 20.
  SEMAPRAX loops over indices. AILANG folds a range.
- Increment the integers from zero up to but excluding 4,096 plus seed,
  keep even values and sum. SEMAPRAX uses local, eager vector helpers.
  AILANG uses std/list. The oracle evaluates an arithmetic series.

The data, predicates and results match. Allocation and traversal strategies
can differ. See [the package trial](../pipeline/README.md) for source costs.

## Reproduce

Use Python 3.11 or later on macOS or Linux. Supply absolute paths to both
executables and a private scratch directory on an executable volume.
From the repository root run

```sh
dir=benchmarks/cross-language-v1/ailang/warm
out=$(mktemp -d "$SSD_SCRATCH/paired.XXXXXXXX")
python3 -IB "$dir/build.py" --compiler "$SPX" --out "$out"
cp "$dir"/*.ail "$dir"/*.spx "$dir"/*.py "$out/"
GOMAXPROCS=1 python3 -IB "$out/measure.py" --ailang "$AILANG" > "$out/result.json"
(cd "$out" && for name in scan records lists; do
    GOMAXPROCS=1 "$AILANG" run --strict-bytecode --caps IO --entry main "$name.ail" || exit 1
done)
```

The measured host used macOS 26.5.1 arm64, Apple clang 21.0.0, Python
3.15.2 and external SSD storage. No CPU affinity was available. Both
timed commands ran with network access denied, private temporary and
home directories, C locale and one Go execution slot. Use equivalent
host restrictions for local comparison. Timing requires trusted inputs.
A refusal, timeout, unexpected stderr, input drift or wrong answer stops
the run. Keep the error with the trial. Use a fresh directory to rebuild.
