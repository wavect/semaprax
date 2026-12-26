# SEMAPRAX native String search (#3164)

On 16 KiB texts with long repeated prefixes, the new native search was
**20.14–21.37× faster** on misses and late hits. All eight
control measurements regressed. Searching a short JSON value cost about
10–25 ns more per call, and a match at byte zero cost about 5–9 ns more.

This local study compares native C emitted by SEMAPRAX at `5b0b90a43`
(the same native search source as `264c64cf6`) and `a76f3b88d`. The latter
includes the shared two-way byte search from `198767ab5`. The
[raw receipt](native-search.json) records the generated C, driver, harness
and input stream SHA-256 digests and every measured block. These timings
cover native helper calls only. They give no whole-program, Web or AiLang
timing and establish no complexity bound.

## Repeated prefixes

The [Web study](STRING-SEARCH.md) supplies the search shapes. The text
consists of repeated `é` characters. The needle is one quarter as long in
bytes and ends in `ê`. For late hits the text also ends in `ê`, so the
first match starts three quarters of the way through. On misses `find`
returns −1 and `contains` returns false.

Each range spans the four per-call medians for `find` and `contains` on
owners and views. Ratios divide each earlier median by its matching
later median before taking the range. Times are in microseconds.

| Text / needle | Case | Before (µs) | After (µs) | Before / after |
| --- | --- | ---: | ---: | ---: |
| 4 / 1 KiB | Miss | 28.750–30.750 | 6.500 | 4.42–4.73× |
| 4 / 1 KiB | Late | 28.875–29.875 | 6.750 | 4.28–4.43× |
| 8 / 2 KiB | Miss | 137.500–144.000 | 13.000 | 10.58–11.08× |
| 8 / 2 KiB | Late | 146.375–148.750 | 13.500–13.750 | 10.81–11.02× |
| 16 / 4 KiB | Miss | 542.625–553.000 | 25.875 | 20.97–21.37× |
| 16 / 4 KiB | Late | 541.250–550.500 | 26.875–27.125 | 20.14–20.48× |

## Control regressions

The small case searches a 30-byte JSON value for `"active"` at byte 16.
The early case finds `key=` at byte zero in 16 KiB. Times here are in
nanoseconds. The last column divides the later median by the earlier one.

| Case | Operation | Before (ns) | After (ns) | After / before |
| --- | --- | ---: | ---: | ---: |
| Small | find, owner | 17.64 | 41.75 | 2.37× |
| Small | find, view | 16.97 | 41.50 | 2.45× |
| Small | contains, owner | 31.74 | 41.69 | 1.31× |
| Small | contains, view | 32.17 | 41.75 | 1.30× |
| Early | find, owner | 6.23 | 11.90 | 1.91× |
| Early | find, view | 6.35 | 11.23 | 1.77× |
| Early | contains, owner | 3.30 | 11.47 | 3.48× |
| Early | contains, view | 2.75 | 11.41 | 4.16× |

## Measurement and replay

The [driver](native_search.py) and [C harness](native_search.c) at
`1dc70e2fd` used Apple Clang 21.0.0 on Darwin arm64. Both captures
compiled serially with `-std=c11 -O2 -Wall -Wextra -Werror -DSPX_NO_ENTRY_WRAPPER`.
Eleven rounds alternate which executable runs first, beginning with the
earlier revision. Each process runs the same cases in the same order.
Four untimed warmup calls precede each block. The median of eleven
`CLOCK_MONOTONIC` block times divided by the repetitions gives each
per-call time. Each repeated-prefix block has eight calls and each
control block has 16,384.

Both `find` paths call `spx_string_find_v1` from zero. The owner path
reads the lengths from String headers and the view path supplies them.
The corresponding `contains` paths use `spx_string_contains` and
`spx_text_contains_v1`. Every iteration dispatches through a volatile
function pointer and checks the result against Python's byte search.
The timer includes dispatch and checks. It excludes compilation, process
startup, input copies, String construction, drops and reporting.

Use trusted compiler libraries for the two revisions. From this directory,
set `scratch` to an empty writable directory and supply the matching
`rlib` and private Cargo `deps` paths for each build. Use absolute paths.
The [capture program](search_capture.rs) takes the same
[operand fixture](../../../tests/language/string_operand_reads.rs) for
both libraries. Only its `native.c` outputs enter the timing run.

```sh
mkdir "$scratch/before" "$scratch/after"
rustc --edition 2021 -L "dependency=$before_deps" --extern "semaprax=$before_rlib" \
  search_capture.rs -o "$scratch/before/capture"
(cd "$scratch/before" && ./capture)
rustc --edition 2021 -L "dependency=$after_deps" --extern "semaprax=$after_rlib" \
  search_capture.rs -o "$scratch/after/capture"
(cd "$scratch/after" && ./capture)
TMPDIR="$scratch" python3 -IB native_search.py \
  "$scratch/before/native.c" "$scratch/after/native.c" > "$scratch/native.json"
```

Use Python 3.10+ and Clang on a POSIX host. Pass `--clang /absolute/path/to/clang`
to select a compiler. Compare the five digests with the receipt before
comparing timings. Timing samples vary with the machine and its load.

## Short and immediate hits after #3170

At `26a965b5c`, needles up to eight bytes use a bounded comparison at
each position. Longer needles get one comparison at the starting offset
before two-way preprocessing. An initial miss resumes at the next byte
so an overlapping match remains eligible.

The [second run](native-short-search.json) pairs this revision with the
original `5b0b90a43` capture. It uses the same driver, harness, inputs
and eleven alternating rounds as above. The baseline was timed again.
All eight control medians improved relative to that paired baseline.

| Operation | Short JSON, ns before → after | First position, ns before → after |
|---|---:|---:|
| find, owner | 18.13 → 7.20 | 7.08 → 2.38 |
| find, view | 17.58 → 7.02 | 6.84 → 2.20 |
| contains, owner | 32.35 → 7.57 | 3.30 → 2.44 |
| contains, view | 34.55 → 7.39 | 2.93 → 2.44 |

The repeated-prefix medians improved by 4.19–4.61× at 4 KiB, 10.11–10.94×
at 8 KiB and 19.79–20.99× at 16 KiB. At 16 KiB the new times were
28.25–29.50 µs, up from 25.875–27.125 µs in the earlier run. The two
optimized revisions were measured in different runs and the baseline
also moved, so this does not isolate a cost of the new branch.
