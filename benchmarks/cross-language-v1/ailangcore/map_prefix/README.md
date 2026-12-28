# Private native text map comparison (#3400)

From the repository root, use an empty absolute scratch directory on the SSD
and a trusted local clang. Python 3 and the C toolchain suffice.

```sh
python3 -IB benchmarks/cross-language-v1/ailangcore/map_prefix/compare.py \
    --scratch "$EMPTY_ABS" > "$EMPTY_ABS.json"
```

This driver compares two complete private v1 lookup and insertion paths.
The base at `54da9584a` caches the first eight bytes of each key. The draft at
`e3e78fb4f` also changes directory maintenance and ring storage, caching
leads after a shared prefix. Timing differences therefore apply to the whole
combination. This experiment makes no change to generated programs.

The driver verifies SHA-256 pins on the base sources, applies the reverse-ordered
line replacements from [archive.json](archive.json) and checks each resulting
file against the original draft digest in [compare.py](compare.py). The shared
length-delimited string helper comes from the pinned base. [model.inc](model.inc)
contains the original sorted-array search and seven key generators from
`tests/language/map_collections_v2/text_model.c` at the draft revision
(full original SHA-256
`2f61c7340b9c81caf3df7f6e029a975fccd2368b748ed5208bb370ebb7279195`).
No archive ref or network access is needed. The wrapper extracts the relevant
runtime functions, gives each copy distinct names and aborts on unexpected
allocation or map failure. It exercises only successful insertions of distinct
keys and lookup with fallback.

## Reading the receipt

The JSON contains raw process output, status, tool and source identities, all
eight timed pairs per cell and medians. One clang build produces one executable.
Each cell checks both instrumented copies, warms both ordinary copies once and
alternates execution order. The monotonic times cover one construction including
string copies and status checks, then 32 passes over the queries including exact
value checks. A compiler memory barrier separates passes. Input preparation,
a check of every key, length and value by sorted rank, and destruction are
outside those times. Small timings can be noisy and share allocator state.

For each sorted or deterministically shuffled input there is one hit and one
absent extension per stored key. The mixed sample adds empty, embedded-zero,
exact-prefix and UTF-8 keys to the archived byte cases. Shared keys agree on at
least 70 bytes. The two groups in ties repeat eight-byte leads. Shrink reserves
the last insertion in both orders to force a 64-byte common prefix down to
zero. Only the draft shrink cell populates the before, after and last refresh
measurements. It requires all 192 previous leads to be recomputed.

* `bytes` counts the map including inline storage plus allocated directory
  and ring capacity including side arrays. `extra_bytes` subtracts the base.
  Identical key allocations, allocator metadata and transient peaks are excluded.
* `build` and `lookup` count operations on separate copies, for one construction
  and **one** query pass respectively. `orders` counts text comparator calls.
  `side` counts additional directory and ring lead tests by draft search,
  including rereads. These are source probes. `ties` counts full comparisons
  after the comparator lead ties, including length-only decisions. `suffix`
  and `prefix` count actual suffix and shared-prefix memcmp calls.
* `leads` counts lead computations including short keys. `refresh` counts
  recomputations from stored entries for ring or directory maintenance.
  These counts omit byte-at-a-time prefix work, moves, and hardware effects.
  Fewer comparisons alone cannot establish a speedup.

## 27 December 2026 on macOS arm64

[All samples and counts](arm64-20261227.json) came from Clang 21.0.0
at `-O2`. Both implementations matched the reference model for every
construction and query. The columns give median microseconds for 32 query
passes and additional bytes of retained map capacity.

| Shape | Order | Current µs | Draft µs | Extra bytes |
| --- | --- | ---: | ---: | ---: |
| Mixed | Sorted | 2655.5 | 3054.5 | 208 |
| Mixed | Shuffled | 1984.5 | 2086.5 | 336 |
| Shared | Sorted | 3379.5 | 2298.5 | 144 |
| Shared | Shuffled | 4446 | 2463 | 208 |
| Ties | Sorted | 2387 | 1709 | 144 |
| Ties | Shuffled | 3121.5 | 2798.5 | 208 |
| Shrink | Sorted | 880 | 1195 | 80 |
| Shrink | Shuffled | 973.5 | 1264.5 | 80 |

The draft reduced text comparator calls in every cell. Sorted mixed
lookups still took longer despite dropping from 13,441 to 4,902 calls
per pass. The draft also did 22,703 side probes there. Each shrink case
recomputed 192 leads at the last insertion. The shared and tie workloads
benefited in both orders. The mixed and shrink workloads lost in both.
These results do not justify switching every text map to the draft layout.
