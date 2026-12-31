# Application throughput after 64 warm-up calls

After AILANG compiled the list and record functions, the measured gap
shrank substantially from the [short trial](README.md). SEMAPRAX's
median time per call was lower on all three programs. **Lists were
closest** at 26.70 µs for local SEMAPRAX vector helpers and 35.18 µs
for AILANG with compilation on. The first native list process averaged
59.29 µs per call. The other two averaged 26.70 and 26.08 µs.

These numbers describe a local Apple M3 Pro run of
[SEMAPRAX cb8b24cd87](https://github.com/wavect/semaprax/commit/cb8b24cd87)
and [AILANG v1.10.0](https://github.com/sunholo-data/ailang/tree/819838b64e6dfe24e0d2aeba010c2f64966ff70c).
The [raw timings](sustained-macos.json) include every process and the
[separate compiler logs](compile-traces-macos.json) cover every AILANG mode.
The benchmark uses a hand-written eager SEMAPRAX list pipeline.
[Issue 3917](https://github.com/wavect/semaprax/issues/3917) tracks
measuring the bundled package and comparing allocations.

## Observations

Launch and warm-up times are medians in milliseconds. Per-call time is
the median of three process averages, with their full range in parentheses.
Throughput is the reciprocal of that median. Peak memory is the maximum
direct child RSS across the three processes.

| Program | Engine or mode | Launch ms | Warm-up ms | µs per call (range) | Calls/s | Peak MiB |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| scan | native | 2.53 | 12.42 | 206.25 (202.35–240.27) | 4,849 | 1.73 |
| scan | default | 19.74 | 151.25 | 2,441.46 (2,405.50–2,469.09) | 410 | 80.62 |
| scan | on | 20.26 | 159.79 | 2,444.42 (2,422.23–2,522.44) | 409 | 80.86 |
| scan | always | 20.24 | 150.04 | 2,529.66 (2,453.83–2,536.95) | 395 | 82.33 |
| scan | off | 19.81 | 152.53 | 2,488.94 (2,482.67–2,495.62) | 402 | 78.59 |
| records | native | 2.03 | 0.47 | 7.87 (7.68–27.73) | 127,082 | 1.34 |
| records | default | 16.72 | 168.69 | 54.67 (53.57–55.49) | 18,290 | 127.89 |
| records | on | 17.60 | 164.75 | 59.34 (53.70–60.08) | 16,853 | 126.92 |
| records | always | 18.09 | 3.07 | 50.88 (50.84–51.60) | 19,652 | 41.17 |
| records | off | 17.35 | 168.56 | 2,694.15 (2,665.83–2,706.89) | 371 | 152.73 |
| lists | native | 2.13 | 1.61 | 26.70 (26.08–59.29) | 37,455 | 1.64 |
| lists | default | 16.29 | 4.09 | 36.65 (34.62–39.03) | 27,283 | 42.11 |
| lists | on | 17.60 | 3.60 | 35.18 (34.81–36.35) | 28,428 | 42.25 |
| lists | always | 17.49 | 2.11 | 35.30 (35.15–35.83) | 28,325 | 41.39 |
| lists | off | 16.28 | 23.27 | 288.58 (255.54–291.96) | 3,465 | 87.91 |

Native build times were 415 ms for scan, 179 ms for records and 259 ms
for lists. The new executables took 357, 321 and 316 ms respectively to
first emit `ready`. Subsequent launches took 2.00–2.53 ms. The already
installed AILANG CLI includes frontend work in its launch interval.
[First-launch investigation](https://github.com/wavect/semaprax/issues/3914)
remains separate from throughput.

In the untimed runs, default and `on` compiled the list pipeline and
record validator loop. Neither compiled `scanRows`, which calls
`std/string.foldChars`. In `always`, the character callback compiled
but `scanRows` still did not. All configurations completed successfully.
A kernel refusal leaves work to the runtime. No compilation messages
appeared with `off`. See [AILANG's mode definitions](https://github.com/sunholo-data/ailang/blob/819838b64e6dfe24e0d2aeba010c2f64966ff70c/docs/docs/reference/env-vars.md#L47-L48).
A separate trace cannot prove when an optimization took effect in each
timed run.

## Protocol

The [generator](sustained.py) reuses the [three workload bodies](README.md#matched-tasks).
Each process prints `ready`, computes seeds 0 through 63, then computes
six groups of 64 seeds through 447. A batch prints the sum of its results.
The observer compares every byte with independently calculated sums.
All 315 timed sums and all 84 trace sums matched. This checks aggregate
answers. Opposing errors within one batch could cancel. The short trial
checks individual answers for the first seven seeds.

The interval starts when the warm-up sum arrives and ends at the last
sum. Divide by 384 for the process average. The observer excludes a
window if the warm-up and next sum arrive together. All 45 windows were
usable. The order starts with native, default, off, on and always, then
rotates left one place per round. Each program ran separately. Tasks
grow slightly with each seed, so the results measure a fixed workload
mix. Three processes give limited evidence about noise and long tails.
The host, restrictions and toolchain match the [short trial](README.md#reproduce).
The host had no CPU pinning. Output costs, batch loops and scheduling
are included. These runs cannot establish a general language ranking.

## Reproduce

From the repository root, with the same environment variables as the
[short trial](README.md#reproduce), run the following commands in order.
Use the same generated directory for both measurement commands.

```sh
dir=benchmarks/cross-language-v1/ailang/warm
base=$(mktemp -d "$SSD_SCRATCH/throughput.XXXXXXXX")
out="$base/fixtures"
python3 -IB "$dir/sustained.py" --out "$out"
cp "$dir"/build.py "$dir"/measure.py "$dir"/throughput.py "$out/"
python3 -IB "$out/build.py" --compiler "$SPX" --out "$out"
GOMAXPROCS=1 python3 -IB "$out/throughput.py" --ailang "$AILANG" --trace > "$base/traces.json"
GOMAXPROCS=1 python3 -IB "$out/throughput.py" --ailang "$AILANG" > "$base/timing.json"
```

The timing command clears trace settings and sets the requested mode
for each child. The default omits the mode variable. An unsupported
mode, process error or unexpected output stops the trial. Preserve that
error instead of publishing a table with missing configurations.
