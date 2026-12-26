# Web Text Toolkit search (#3165)

For repeated UTF-8 prefixes, the new Toolkit loader reduced all 12 median
host-call times. The ratios of old to new medians ranged from **168× to
768×**. The cost was a larger JavaScript loader, from 18,657 to 20,281
bytes (+1,624 bytes, 8.7%). Both captured Wasm files measured 1,406 bytes.

The [raw receipt](toolkit-search.json) compares SEMAPRAX compiler revisions
`5b0b90a432b750cbf4cce89da8049cb64deaa88b` (same search source as
`264c64cf6`) and `a76f3b88d33e277f73d29234c2b0bea0e1d30d98` under Node
v24.15.0. The emitted `text-toolkit-v1` loader now shares a two-way byte
matcher between `spx_string_find_v2` and `contains`. The [earlier Web
comparison](STRING-SEARCH.md) exercised a different host. No peer compiler
or browser was timed here.

## Median nanoseconds per call

| Text bytes | Needle bytes | Match byte offset | find before | find after | contains before | contains after |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 4,096 | 1,024 | miss | 1,483,709 | 7,416 | 1,397,583 | 7,334 |
| 4,096 | 1,024 | 3,072 | 1,463,916 | 8,708 | 1,410,417 | 8,334 |
| 8,192 | 2,048 | miss | 5,764,542 | 14,500 | 5,633,500 | 14,500 |
| 8,192 | 2,048 | 6,144 | 5,742,958 | 16,541 | 5,627,000 | 16,458 |
| 16,384 | 4,096 | miss | 22,896,291 | 30,792 | 21,934,292 | 28,542 |
| 16,384 | 4,096 | 12,288 | 22,896,125 | 33,375 | 21,938,541 | 32,708 |

The needle consists of repeated `é` ending in `ê`. Text containing only
`é` gives a miss. Changing its last character to `ê` gives the last possible
match. After four warmups the [driver](string_search.mjs) times eleven
individual calls per cell using `process.hrtime.bigint()`, alternating
which loader goes first. The sixth sorted observation is the median.
Across all sizes, new raw samples ranged from 7,333 to 36,042 ns for
`find` and 7,250 to 38,000 ns for `contains`.

The timed calls use existing handles in a private arena. Compilation,
instantiation, input copies, UTF-8 validation at literal creation, result
checks, drops and settlement fall outside the timer. These stress cases
cannot rule out regressions on small or early matches, establish a
complexity bound or predict whole-program latency.

## Replay

Use trusted captures only. With the [capture source](search_capture.rs)
and [driver](string_search.mjs) from `492145eee23e8c1eddbff49a4f5311365aa303f6`,
run the first block twice from this directory. Set `dest` to a separate
empty directory for each revision (`$scratch/before` or `$scratch/after`),
`rlib` to its compiled SEMAPRAX library and `deps` to its dependencies.
Use the Rust compiler that built that library.

```sh
rustc --edition=2021 -L "dependency=$deps" --extern "semaprax=$rlib" \
  search_capture.rs -o "$dest/emit"
(cd "$dest" && ./emit)
```

Keep each loader beside its matching `toolkit.wasm`. Run the paired driver
once, comparing `before` and `after` in the receipt to the SHA-256 digests
of the original loader files. Timings vary with engine, machine and load.

```sh
node string_search.mjs --toolkit "$scratch/before/toolkit.mjs" \
  "$scratch/after/toolkit.mjs" > "$scratch/toolkit-search.json"
```

The driver exposes the arena factory and descriptor in memory for the
measurement. It checks an empty capability list, absence of the file-read
import and two calls returning 2 from each paired Wasm module. It compares
both hosts with Node Buffer operations on 4,961 pairs and 79,626 starting
offsets, including empty needles, embedded NUL and starts inside a UTF-8
character. Invalid offsets must return status 23 and leave the output
slot untouched. Malformed literals and stale handles must poison the arena.
