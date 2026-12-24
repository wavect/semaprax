# Native loops v1

Audience: compiler contributors who change the C11 backend.

Seven small programs measure what generated C costs beside C written by hand.
Each program in [`programs/`](programs/) has one counterpart in [`c/`](c/) with
the same algorithm and result. The C file builds twice:

- **checked C** (`-DCHECKED`) makes the same overflow, remainder, bounds and
  call-depth checks as SEMAPRAX;
- **plain C** has none of them.

| Program | Work in one run |
| --- | --- |
| `vector_sum` | 60,000 sums over 4,096 `i64` elements |
| `nested_loops` | 144 million inner iterations with a remainder test |
| `string_building` | 4,000 texts of about 1,000 appended numbers |
| `map_counting` | 2 million counts over 200 text keys |
| `recursion` | `fib(38)` |
| `byte_scan` | 12,000 word counts over 21,500 bytes |
| `text_index` | 40,000 indexed scans over 230 bytes |

## Run

```sh
python3 benchmarks/native-loops-v1/measure.py --semaprax target/debug/semaprax
```

Repeat `--semaprax LABEL=PATH` to compare two compilers in one interleaved run.
The script fails when two variants print different results. Every variant uses
`clang -std=c11 -O2`, the flags of `semaprax build`. Retired instructions come
from `/usr/bin/time -l` on macOS; other systems report only user CPU time.

## Results

Measured on 2026-12-22 on an Apple M3 Pro with macOS 26.5.1 and Apple clang
21.0.0, nine interleaved runs per variant. Other builds kept the load average
between 6 and 8. Compare the instruction counts: they varied by under 2%, except
in the smallest `text_index` rows, while user CPU time often varied by 20% or
more. `before` and `after` are debug builds of the compiler around the change for
#2916. Their C for these programs differs only in the two places described below.

| Program | Variant | Instructions (millions, median) | Spread | User CPU ms (median) | min to max |
| --- | --- | ---: | ---: | ---: | ---: |
| byte_scan | before | 4,248 | 0.52% | 220 | 180 to 250 |
| byte_scan | after | 2,436 | 0.43% | 140 | 110 to 150 |
| byte_scan | checked C | 2,252 | 0.54% | 130 | 110 to 140 |
| byte_scan | plain C | 851 | 0.95% | 70 | 60 to 90 |
| map_counting | before | 2,574 | 0.84% | 200 | 160 to 240 |
| map_counting | after | 1,272 | 0.93% | 120 | 110 to 130 |
| map_counting | checked C | 1,862 | 0.91% | 160 | 130 to 170 |
| map_counting | plain C | 1,846 | 0.72% | 160 | 130 to 170 |
| nested_loops | before | 1,783 | 0.50% | 110 | 110 to 130 |
| nested_loops | after | 1,783 | 0.64% | 110 | 90 to 170 |
| nested_loops | checked C | 1,781 | 0.70% | 100 | 90 to 130 |
| nested_loops | plain C | 1,820 | 0.84% | 120 | 100 to 140 |
| recursion | before | 4,330 | 1.00% | 350 | 290 to 400 |
| recursion | after | 4,336 | 0.63% | 350 | 310 to 400 |
| recursion | checked C | 2,760 | 1.49% | 390 | 360 to 410 |
| recursion | plain C | 1,221 | 1.17% | 130 | 120 to 140 |
| string_building | before | 7,048 | 0.43% | 460 | 400 to 520 |
| string_building | after | 4,435 | 0.47% | 280 | 240 to 320 |
| string_building | checked C | 2,978 | 1.09% | 180 | 160 to 200 |
| string_building | plain C | 2,955 | 0.64% | 180 | 150 to 210 |
| text_index | before | 30,111 | 0.27% | 1660 | 1470 to 1890 |
| text_index | after | 61 | 7.35% | 0 | 0 to 0 |
| text_index | checked C | 61 | 4.09% | 0 | 0 to 0 |
| text_index | plain C | 34 | 5.76% | 0 | 0 to 0 |
| vector_sum | before | 1,495 | 0.45% | 80 | 70 to 90 |
| vector_sum | after | 1,495 | 0.56% | 80 | 70 to 90 |
| vector_sum | checked C | 1,245 | 0.62% | 80 | 70 to 100 |
| vector_sum | plain C | 260 | 0.90% | 10 | 10 to 20 |

A process that does almost no work retires about 11 million instructions. That
matters only in the last three `text_index` rows, which also run for less than
the 10 ms the clock resolves.

## What changed

- **UTF-8 checks on every read.** `str_as_bytes`, `str_byte_at` and
  `str_len_bytes` walked the whole text of a `borrow str` parameter that had
  already been checked on entry or where it was produced. An indexed loop took
  quadratic time. These reads no longer repeat the check.
- **`snprintf` for decimal digits.** `string_from_i64` and `string_from_usize`
  write the digits directly. The C counterparts still call `snprintf`, which is
  why the generated map program needs fewer instructions than they do.

## Appending in place (#2931)

`text += more` allocated and copied the joined text each time. It now
[writes into the same allocation](../../docs/NATIVE-STRING-CONTENTS-V1.md#appending-in-place)
while there is room. Measured later the same day with the same script, nine
interleaved runs, load average about 9. `before` already contains the changes
above.

| Program | Variant | Instructions (millions, median) | Spread | User CPU ms (median) | min to max |
| --- | --- | ---: | ---: | ---: | ---: |
| string_building | before | 4,433 | 0.36% | 270 | 250 to 290 |
| string_building | after | 1,718 | 0.31% | 90 | 80 to 100 |
| string_building | checked C | 2,977 | 0.38% | 170 | 150 to 190 |
| string_building | plain C | 2,955 | 0.47% | 170 | 150 to 180 |

The old cost was quadratic in the text length, the new one is linear. One text of
`count` appended numbers, three runs each, varying by under 1.5%:

| Appended numbers | Before (million instructions) | After |
| ---: | ---: | ---: |
| 100,000 | 4,709 | 60 |
| 200,000 | 19,714 | 109 |

The C counterparts call `snprintf` for each number, which is why the generated
program needs fewer instructions than they do.

## What remains


- `recursion`: each call returns its value through memory beside a status and
  counts its depth in the context, at about 1.6 times the instructions of
  checked C. User CPU time did not separate the two.
- `vector_sum`: one more instruction per element than checked C.
- `nested_loops` already matches checked C.

These figures describe seven programs on one loaded machine. They say nothing
about other languages, compilers or processors.

