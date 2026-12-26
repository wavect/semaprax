# Agent programs v1

Audience: compiler contributors who look for slow paths in any route.

This suite times one compiler on every route a program can take: `check`, the
native and web builds, the native program, the Wasm program under Node, and the
interpreter. It covers:

- five programs in [`programs/`](programs/), for work that agents write often;
- the seven programs of [`native-loops-v1`](../native-loops-v1/README.md);
- the ten Kōdo comparison programs, `sum64` and `map100000`, which have recorded
  competitor times.

The first two groups have a JavaScript counterpart in [`js/`](js/) that prints
the same answer.

| Program | Work in one run |
| --- | --- |
| `text_append` | 600,000 appends to one text, 2.3 MB at the end |
| `word_counters` | 500,000 `map_add` calls over 5,000 text keys |
| `insertion_sort` | insertion sort of 3,000 `i64` values |
| `path_count` | recursive path count with a `requires` clause |
| `line_parse` | builds 1 MiB of `fieldN=value` lines, then finds, slices and parses each |

`line_parse` builds its input in memory. At the original measurement,
`file_read_text` accepted at most 65,536 bytes. The single-file limit
is now 1 MiB with an explicit read grant.

## Run

```sh
python3 benchmarks/agent-programs-v1/measure.py --semaprax target/release/semaprax \
  --profile release --commit "$(git rev-parse --short HEAD)" --output receipt.json
```

Each figure is the median of three interleaved runs. A new executable is started
once untimed, because macOS inspects it on first start. The receipt also holds
CPU time, peak memory, retired instructions, every refusal, and the load average
around each program.

## Results

Measured on 2026-12-23 at `af7edf325` on an arm64 Mac with 11 cores, macOS 26.5.1,
Apple clang 21.0.0 and Node 24.15.0. The compiler was a release build without LTO
and with 16 codegen units; the shipped profile uses thin LTO and one unit. Other
builds kept the load average between 4.6 and 13.7. The full receipt is
[`results/2026-12-23.json`](results/2026-12-23.json). Times are wall milliseconds.

| Program | `check` | Native build | Native run | Wasm run | Interpreter | Node JS | Native peak MB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `text_append` | 67 | 89 | 16 | refused (a) | 25,859 | 107 | 7.6 |
| `word_counters` | 84 | 169 | 86 | 1,369 | 1,049 | 107 | 1.8 |
| `insertion_sort` | 74 | 149 | 24 | 638 | 3,507 | 77 | 1.3 |
| `path_count` | 75 | 158 | 17 | 196 | 4,339 | 80 | 1.3 |
| `line_parse` | 80 | 161 | 3,818 | failed (b) | 11,587 | 95 | 8.7 |
| `byte_scan` | 67 | 110 | 120 | 18,870 | refused (c) | 403 | 1.4 |
| `map_counting` | 86 | 169 | 116 | 1,544 | 2,332 | 129 | 1.3 |
| `nested_loops` | 71 | 94 | 107 | 8,770 | refused (c) | 233 | 1.3 |
| `recursion` | 65 | 85 | 255 | 2,913 | refused (c) | 351 | 1.3 |
| `string_building` | 68 | 99 | 82 | refused (a) | 3,769 | 136 | 1.5 |
| `text_index` | 187 | 460 | 10 | 957 | refused (c) | 119 | 1.3 |
| `vector_sum` | 94 | 155 | 78 | 12,451 | refused (c) | 209 | 1.3 |
| `map100000` | 76 | 151 | 10 | 226 | 192 | not written | 5.5 |
| `sum64` | 73 | 165 | 3 | 77 | 73 | not written | 1.4 |
| Kōdo programs, median of ten | 78 | 162 | 3 | 81 | 78 | not written | 1.3 |

- (a) The default web build refuses the program with `SPX-W116`.
- (b) The program stops at run time: Wasm text joins are limited to 65,536 bytes.
- (c) The program needs more than 160,000,000 steps, the highest `--max-steps`.

`text_index` ran while the machine was busy: its `check` took 187 ms of wall time
but 102 ms of CPU time. Wasm, interpreter and Node times include process start.

### Wasm after issue 2996

One run each on 2026-12-23, in wall seconds with Node start included, at a load
average between 5.5 and 7.2. "Before" is the compiler without the changes of the
issue. The compilers were built with different profiles, which does not matter
here: only the generated package ran. Every pair printed the same answer.

| Program | Before | Now |
| --- | ---: | ---: |
| `byte_scan` | 20.18 | 1.62 |
| `vector_sum` | 11.85 | 0.40 |
| `nested_loops` | 8.01 | 0.46 |
| `recursion` | 2.98 | 0.41 |

The first version of the windows made `insertion_sort` slower, because every
write gave its window up: 1.94 seconds. With windows that survive a write it
takes 0.57. That second figure comes from the built package with the new module
functions and host text put in by hand; no compiler had been built from the
change yet.

One run of the whole set on the same day, at a load average between 8.1 and 9.3,
printed the same answers natively and on Wasm. An empty `main` takes 78 ms on
Wasm, nearly all of it Node start, and 4 ms natively. With those taken off, these
programs take more than three times as long as native code:

| Program | Native ms | Wasm ms | Times | Most frequent host calls, or likely cause |
| --- | ---: | ---: | ---: | --- |
| `string_building` | 75 | 4,390 | 58 | host calls that join, copy and drop texts |
| `line_parse` | 11 | 624 | 56 | the same, and text search |
| `text_append` | 12 | 601 | 51 | the same |
| `map100000` | 5 | 220 | 41 | map calls |
| `text_index` | 2 | 90 | 37 | not examined |
| `word_counters` | 88 | 2,419 | 27 | map calls and text drops |
| `insertion_sort` | 19 | 492 | 26 | one host call for each write |
| `map_counting` | 112 | 1,974 | 18 | map calls and text drops |
| `byte_scan` | 118 | 1,426 | 12 | no host calls in the loop; each read goes through a checked function |
| `vector_sum` | 77 | 398 | 5 | no host calls in the loop; each read goes through a checked function |
| `nested_loops` | 114 | 557 | 5 | not examined |

`recursion` and `path_count` stay below three times. `sum64` and the Kōdo
programs finish within the noise of Node start, so they show no ratio.

#### Texts in module memory

A module with text now holds its texts itself and calls the host only when a
limit or its 16 MiB of room is reached. These figures come from built packages
with the new module functions and host text put in by hand; no compiler had been
built from the change yet. Both packages ran in turn in one Node process, without
its start, at a load average between 32 and 34. Each figure is the least CPU time
of four runs, so do not compare it with the table above. Every pair returned the
same value.

| Program | Before, CPU ms | Now, CPU ms | Host calls before | Now |
| --- | ---: | ---: | ---: | ---: |
| `string_building` | 6,192 | 122 | 16,016,000 | 0 |
| `text_append` | 939 | 18 | 2,400,002 | 0 |
| `line_parse` | 898 | 20 | 2,211,370 | 0 |
| `word_counters` | 3,396 | 692 | 4,505,003 | 505,003 |
| `map_counting` | 2,888 | 1,163 | 6,000,053 | 2,000,053 |
| `map100000` | 315 | 172 | not counted | not counted |
| `text_index` | 73 | 62 | 52 | 0 |
| `byte_scan` | 1,717 | 1,754 | 14,020 | 0 |

The other programs use no text, so their packages did not change. What remained in
`word_counters`, `map_counting` and `map100000` was one host call for each map
operation. With maps in module memory too, they make none (same method, least of
three runs, load average above 40):

| Program | Before both changes, CPU ms | Now, CPU ms |
| --- | ---: | ---: |
| `map_counting` | 2,867 | 133 |
| `word_counters` | 3,193 | 108 |
| `map100000` | 300 | 21 |

The memory of a module with text or maps starts at 384 KiB, or 640 KiB if it also
reads single bytes, and grows on demand. Its tables count for 1 MiB more if vectors
hold texts. A page that nothing reached takes no real memory. For a program that joins and prints
"hello world" (medians of 300 starts, compile and run included, load above 40):

| Hello-world package | Memory | Module | Start and run |
| --- | ---: | ---: | ---: |
| Texts with the host | 256 KiB | 1,982 bytes | 0.36 ms |
| Texts in 17 MiB of fixed memory | 16,960 KiB | 3,322 bytes | 0.41 ms |
| Texts in growing memory | 320 KiB | 3,402 bytes | 0.41 ms |

`text_append` grows to 133 pages and `line_parse` to 69, which took up to 5 ms of
the run in one comparison. `string_building` never grows.

#### Vectors in module memory

Vectors of scalars, and of records of scalars, live there too. The windows for
their elements are gone: the module reads the vector itself. In this table the host
still sorts; a later section moves that too. Same method, least of seven runs, load average between 28
and 40; `sorts` sorts 4,000 numbers and reads them back, 60 times:

| Program | Before, CPU ms | Now, CPU ms | Host calls before | Now |
| --- | ---: | ---: | ---: | ---: |
| `insertion_sort` | 744 | 18 | 2,256,558 | 0 |
| `vector_sum` | 493 | 460 | 4,114 | 0 |
| `sorts` | 329 | 233 | 241,080 | 60 |

A vector takes 8 bytes for each element it has room for, plus 16, rounded up to a
power of two: 128 KiB for the longest, 8,192 elements, of which only the pages that
hold elements take real memory. The functions add about 0.8 to 1.1 KiB to a module.

The memory may grow to 530 MiB, which is room for 4,096 of the longest vectors: 16 for
each of the 256 calls that can be active. The host keeps any more, and an embedder can
lower the limit with [`maxMemoryBytes`](../../docs/WASM-SCALAR-EXPORTS-V1.md#memory-of-the-module).
The first limit was
17 MiB, or about 130 long vectors, and past it every access was a host call. A recursion
250 calls deep, with 300 elements in each vector of room 8,192; CPU ms after the first
of four runs, and resident memory of the process after the last:

| Vectors in each call | Windows at `0ce4c4ad6` | Now, by hand | Windows, MB | Now, MB |
| ---: | ---: | ---: | ---: | ---: |
| 4 | 145 to 152 | 7 to 9 | 170 | 88 |
| 5 | 165 to 232 | 9 | 229 | 98 |
| 8 | 279 to 312 | 5 to 12 | 250 | 128 |

With 16 in each call the shadow stack of the module ends first, before and after.

#### Vectors of texts in module memory

Vectors of `string`, and of records with one or two texts and scalars, live there too:
making, pushing, reading a field, replacing, copying out, reserving, clearing and
dropping are module functions. Sorting and consuming loops (`for own`) followed, as the
next section says; in this table they are host calls. Vectors of vectors stay with the host. A module
with such vectors has a table for all 65,536 texts that the host admits, in place of
2,048. Printing packages have the same memory as others and never had a fixed one.

Host-only package, package as compiled at `efbdfef35`, and the same with these functions
added by hand; one Node process for each line, least CPU time of 9 to 15 runs, load
average between 11 and 17:

| Program | Host, CPU ms | Compiled, CPU ms | By hand, CPU ms | Host calls at the end |
| --- | ---: | ---: | ---: | ---: |
| Word count, 1,801 words, returns a number | 6.3 | 2.7 | 0.2 | 0 |
| Word count that prints 12 lines | 6.2 | 2.5 | 0.3 | 12, one for each line |
| Two lists of 8,000 numbers as text | 54.6 | 130.0 | 2.9 | 0 |
| 120 records with two texts, each changed | 1.3 | 0.9 | 0.1 | 0 |
| Sort and consume lists and records | 2.6 | 1.3 | 0.8 | 205 |

The third line was slower as compiled than with the host alone: the texts filled the
table of 2,048, and each new text looked through all of it.

#### Sorting and consuming loops in the module

The module sorts its vectors itself, by one or more fields, and hands out the elements
of a consuming loop. The sort is a stable merge sort, so equal elements keep their order
as on the host and in the interpreter. It needs room for a second copy of the elements;
without it, or with `Bytes` among them, the host sorts.

Host-only package, package as compiled at `efbdfef35`, and the same with these functions
added by hand; one Node process for each line, least CPU time of 5 to 9 runs, load
average up to 32:

| Program | Host, CPU ms | Compiled, CPU ms | By hand, CPU ms | Host calls at the end |
| --- | ---: | ---: | ---: | ---: |
| Sort 4,000 numbers and read them back, 60 times | 317 | 227 | 24 | 0 |
| Sort and consume lists and records of texts | 7.6 | 3.1 | 0.7 | 1 |
| Sort 210 short vectors of records by one or two fields | 22.0 | not measured | 1.3 | 210 |

#### What the host still does

No program of the set makes a host call any more. "Host only" is the same package with
every text, map and vector at the host:

| Program | Host only | Now |
| --- | ---: | ---: |
| `string_building` | 16,016,000 | 0 |
| `map_counting` | 6,000,053 | 0 |
| `word_counters` | 4,505,003 | 0 |
| `text_append` | 2,400,002 | 0 |
| `insertion_sort` | 2,256,555 | 0 |
| `line_parse` | 2,211,370 | 0 |
| `scale` | 500,015 | 0 |
| `vector_sum` | 4,114 | 0 |
| `byte_scan` | 2,021 | 0 |
| `text_index` | 52 | 0 |
| `nested_loops`, `path_count`, `recursion`, `sum` | 0 | 0 |

What remains shows in other programs, here with their counts:

| Still at the host | Host calls | In |
| --- | --- | --- |
| Vectors beyond the first 4,096 alive, or 16,384 in a program with vectors of vectors | One for each operation | 1,977 for 16,600 rows |
| `Vec<Bytes>`, but not the `Bytes` in it. A Web package can fill, count and drop one, but not read it | One for each operation | 7 for two elements, a reserve and a change |
| Noting the fields of records of scalars that are sorted by a field | `vec_sort_by` 1 for each of the first 16 types, then 1 for each new vector | 1 for 210 vectors |
| Printing | `output_write` 1 for each 4,080 bytes, and 1 for a longer text | 1,690 for a million lines |
| A failed contract or operation | `contract_fail` 1, and the program ends | Every program that fails |

A vector of records with exactly two `Bytes` and one scalar has no calls to count:
Web packages refuse it with `SPX-W131`.

The module gathers short writes in one block for each channel, and the host takes a
block when it is full and when the call ends. A program that prints a million numbers,
6.9 MB, takes 51 ms of CPU time with these functions added by hand; with a host call for
each line it took 173 ms in the same process. The host hands out both channels after the
call, and nothing after a failure.

#### The whole set from a compiled package

Texts and maps as compiled at `62e44cbd0`, vectors added by hand as above; one Node
process for each program, least CPU time of three runs, load average from 2 to 14.
"Host" is the same package with every text, map and vector at the host. All three
returned the same value for every program.

| Program | Host, CPU ms | Texts and maps, CPU ms | And vectors, CPU ms | Host calls at the end |
| --- | ---: | ---: | ---: | ---: |
| `byte_scan` | 1,429 | 1,369 | 1,346 | 0 |
| `map_counting` | 1,734 | 94 | 94 | 0 |
| `nested_loops` | 227 | 226 | 226 | 0 |
| `recursion` | 291 | 290 | 286 | 0 |
| `string_building` | 4,013 | 86 | 84 | 0 |
| `text_index` | 63 | 54 | 54 | 0 |
| `vector_sum` | 400 | 419 | 384 | 0 |
| `insertion_sort` | 625 | 576 | 16 | 0 |
| `line_parse` | 758 | 16 | 23 | 0 |
| `path_count` | 17 | 18 | 18 | 0 |
| `text_append` | 676 | 19 | 14 | 0 |
| `word_counters` | 2,653 | 111 | 116 | 0 |
| `map100000` | 251 | 5 | 20 | 0 |

`map100000` and `line_parse` have the same code in both later columns, so differences
there show the noise of so short a run.

A word count with `text.split(" ")` over 1,801 words gained nothing from texts and maps
alone: the text of a `str` came from the host, and every part, key and map followed it
there. With that function in the module too it takes 3.0 ms in place of 8.0, and its
7,208 host calls are for the vector of texts, which the section above moved as well.

The same set with vectors as compiled at `efbdfef35`, on a busier machine, gave the
same values, no host call, and times that agree: `insertion_sort` 13 ms against 678 at
the host, `vector_sum` 412 against 391, `text_append` 14 against 690.

#### Wasm against native code and the interpreter

Compiled at `e03a1a988`, on 2026-12-24. Every figure is wall / CPU milliseconds of a
whole process, least of five, one program at a time; other work kept the load average as
shown. The ratio takes off an empty `main`: 90 / 87 ms on Wasm, nearly all of it Node
start, and 4 / 3 ms natively. "Before" is the wall ratio of the table under issue 2996.
All routes that finished printed the same answer, and no Wasm program called the host.

| Program | Native | Wasm in Node | Interpreter | Wasm / native | Before | Load |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `text_index` | 7 / 5 | 135 / 134 | over the step limit | 15.0 / 21.1 | 37 | 22 to 30 |
| `byte_scan` | 121 / 117 | 3,072 / 2,061 | over the step limit | 25.4 / 17.3 | 12 | 33 to 39 |
| `vector_sum` | 92 / 87 | 1,041 / 566 | over the step limit | 10.8 / 5.7 | 5 | 28 to 33 |
| `nested_loops` | 125 / 120 | 688 / 656 | over the step limit | 4.9 / 4.9 | 5 | 34 to 26 |
| `map100000` | 10 / 8 | 104 / 111 | 1,639 / 1,144 | 2.6 / 4.4 | 41 | 34 to 34 |
| `line_parse` | 16 / 13 | 116 / 118 | 3,816 / 2,028 | 2.2 / 3.1 | 56 | 41 to 40 |
| `text_append` | 17 / 14 | 112 / 117 | 2,061 / 1,534 | 1.7 / 2.8 | 51 | 32 to 31 |
| `insertion_sort` | 23 / 21 | 146 / 136 | 46,032 / 24,500 | 3.0 / 2.7 | 26 | 32 to 41 |
| `recursion` | 352 / 327 | 644 / 588 | over the step limit | 1.6 / 1.5 | below 3 | 26 to 33 |
| `map_counting` | 109 / 105 | 212 / 210 | 26,639 / 15,192 | 1.2 / 1.2 | 18 | 39 to 34 |
| `string_building` | 88 / 86 | 199 / 186 | 20,539 / 16,490 | 1.3 / 1.2 | 58 | 33 to 22 |
| `path_count` | 22 / 15 | 107 / 102 | 42,944 / 29,088 | 1.0 / 1.2 | below 3 | 41 to 32 |
| `word_counters` | 87 / 85 | 169 / 159 | 10,709 / 7,567 | 1.0 / 0.9 | 27 | 30 to 34 |
| `sum64` | 4 / 3 | 86 / 88 | 625 / 442 | none | none | 41 to 40 |

The interpreter column is for this compiler build only: its empty program takes 650 / 434
ms, against 73 ms of wall time for the release build of the first table. "Over the step
limit" means more than 160,000,000 steps.

Programs over the limit ran once. In wall time, the programs that write texts, maps and
vectors went from 18 to 58 times native code to 1 to 3 times. In CPU time `map100000` (4.4)
and `line_parse` (3.1) are above three, but take 10 to 16 ms natively, and part of the rest
is V8 compiling. A second five runs gave `map100000` 1.9 / 2.3.

Four loop programs stay above three times, and none of them calls the host. `vector_sum`,
`byte_scan` and `nested_loops` did not improve; their second runs gave 7.5 / 6.0, 22 / 17
and 5.8 / 5.2. `byte_scan` and `vector_sum` have higher ratios than before, on a machine
three to four times as loaded. `text_index` takes about 3 ms natively, so its ratio is
rough: 101 / 34 the second time. Nearly all the time is in the loops, and code that V8
optimizes from the start is no faster:

- `byte_scan` and `text_index` cleared 8 bytes with `memory.fill` before each byte they
  read. The compiler now writes stores for up to 96 bytes, which V8 runs faster than its
  `memory.fill` up to about 128. Put in by hand into packages built at `661305405`, the
  call of `main` went from 1,854 to 798 CPU ms and from 65 to 24, least of five runs at a
  load average between 20 and 28. The rest was not examined.
- `vector_sum` called two module functions for each element, one for the length and one
  for the element, and each looked the vector up again. A loop that only reads a vector
  of scalars now looks it up once. Put in by hand into a package built at `661305405`,
  the call of `main` went from 330 to 183 CPU ms, least of five runs.
- `nested_loops` checks each addition, multiplication and remainder inline. Which check
  costs most was not measured.

## Three loops after the byte-view and range changes

On 26 December 2026, [the receipt for `057a62a95`](results/loops-057a62a95.json)
records three interleaved runs per engine after one warm-up. Each run starts
a new process. Native, Web under Node and JavaScript under the same Node
produced the recorded answers on every run. No other build ran during the
measurement. The one-minute load average was 2.91 on this 11-core arm64 Mac.

| Program | Native ms | Web ms | Node JS ms | Web / native | Web / JS |
| --- | ---: | ---: | ---: | ---: | ---: |
| `byte_scan` | 112.6 | 539.7 | 367.7 | 4.80 | 1.47 |
| `vector_sum` | 71.4 | 240.1 | 194.4 | 3.36 | 1.23 |
| `nested_loops` | 88.7 | 211.1 | 179.6 | 2.38 | 1.18 |

These are median wall times. Median CPU ratios for Web relative to native
were 4.78, 3.44 and 2.42 respectively. The earlier ratios at `e03a1a988`
were about 25, 11 and 5 by wall time under greater machine load. The change
in load and compiler revision prevents assigning the improvement to one
optimization. The JavaScript programs omit integer overflow checks.

Run [`measure_loops.py`](measure_loops.py) with the same arguments as
`measure.py` above, naming a new output file. The compiler here came from
the Cargo test build with debug information and incremental compilation
disabled. Each native and Web artifact was built once, outside the timer.

### Byte traversal with a local for the checked byte

At [`1339664d6`](results/byte-scan-1339664d6.json) the Web loop keeps the
byte returned by a successful checked lookup in a local. The out-of-range
path still traps. The same source, JavaScript comparison, runner, Node and
Clang versions as above produced `993625` on all engines. Use
`--program byte_scan` to repeat just this comparison.

| Revision | Web wall ms | Web CPU ms | JS wall ms | Native wall ms |
| --- | ---: | ---: | ---: | ---: |
| `057a62a95` | 539.731 | 532.525 | 367.742 | 112.558 |
| `1339664d6` | 368.140 | 369.183 | 367.565 | 111.864 |

The median Web wall time fell 31.8% and CPU time fell 30.7%. The one-minute
load average before the second run was 5.03. Three samples per engine show
no clear difference from the JavaScript time on this input. Native still
finished about 3.3 times as fast. Other code changed between revisions.

## Interpreter append scaling

Using the same compiler at `057a62a95`, one fresh `run --json --max-steps
160000000` invocation per size gave the following results. The input is
[`text_append.spx`](programs/text_append.spx) with the loop end set to
100,000 or 200,000. Each iteration appends three strings.

| Appends | Returned bytes | Steps | Wall ms | Million steps/s |
| ---: | ---: | ---: | ---: | ---: |
| 300,000 | 1,088,890 | 2,400,011 | 315 | 7.62 |
| 600,000 | 2,288,890 | 4,800,011 | 613 | 7.83 |

Doubling the work took 1.95 times as long in these two runs. These are
single observations including startup and checking in a debug compiler.
Use them to assess scaling on this input. The older release timings below
used different build settings and machine load.

## Recorded competitor times

No competitor toolchain is installed on this machine. These are the times
recorded in earlier reviews, not current ones. Machine load differed, so treat
small differences as unknown.

| Work | Competitor, as recorded | SEMAPRAX now | Outcome |
| --- | ---: | ---: | --- |
| Check one small file | AILANG 1.1.0 (`154bc3a`, December 2026): 26 ms | 78 ms | about 3 times slower |
| Build a small program | Kōdo `a39961b4` (2026-12-20): 701 ms | 162 ms | faster |
| Run a small program | Kōdo `a39961b4` (2026-12-20): 5.7 ms | 3.4 ms | faster |
| `sum64`, native | AiVM beta.58 (`4d7b1431`, 2026-12-21): 13.1 ms | 3.4 ms | faster |
| `sum64`, Wasm in Node | AiVM beta.58 (`4d7b1431`, 2026-12-21): 78.6 ms | 77.0 ms | no difference shown |
| `map100000`, native | AiVM beta.58 (`4d7b1431`, 2026-12-21): 85.3 ms | 10.1 ms | faster |

Sources: [AILANG](../../docs/AILANG-SEVENTH-REVIEW.md),
[Kōdo](../../docs/KODO-SECOND-REVIEW.md),
[AiVM scale](../../docs/AILANGCORE-SCALE-REVIEW.md), [AiVM execution](../../docs/AILANGCORE-EXECUTION-REVIEW.md).

## Causes of the largest costs

- **Reading a large text copies it.** `string_find` and `string_slice` copy the
  whole text for each argument, whether it is an owned `string` or a
  `borrow str`. `line_parse` spends its time in `memmove`, and doubling the text
  takes about four times as long. With those three copies removed by hand from
  the generated C, the program prints the same answer in about 20 ms, with
  344 million instructions in place of 45,930 million.
  Fixed after this measurement: a named text or view is read in place, and
  `line_parse` takes about 10 ms of CPU time.
- **Wasm calls JavaScript for each checked operation.** Addition, subtraction,
  multiplication and remainder are imported functions, as are vector and byte
  reads. In `nested_loops` those calls take about three quarters of the time. A
  hand-written Wasm loop with inline overflow checks gives the same answer in
  about 340 ms, process start excluded.
  Fixed after this measurement for programs without vectors, bytes or records:
  `nested_loops` takes 0.47 seconds and `recursion` 0.33.
  Vector and byte elements are now read from the module's memory, which the web
  host fills. A write is still one call, and so is a read in no order over a text
  longer than 256 KiB.
- **The interpreter copies text on append.** `string_concat` copies its input
  and then builds the joined text. Going from 300,000 to 600,000 appends raised
  the time from 5.5 to 26.6 seconds.
  Fixed after this measurement: 200,000 appends went from 28.4 to 0.3 seconds.
  `text = text + a + b` still copied and is fixed since 2026-12-25.
- **Each compiler process verifies its own integer printer.** The source digest
  uses the canonical formatter, which first replays embedded renderer programs.
  This takes about 55 ms of CPU time in every `check`, build and run of a program
  that contains an integer literal. Larger programs add about 0.45 ms per
  function.

These figures describe one loaded machine and small programs. Node stands in for
TypeScript; its counterparts do not check integer overflow.
