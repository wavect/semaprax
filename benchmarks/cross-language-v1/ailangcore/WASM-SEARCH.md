# In-module byte search (#3166 and #3168)

On an Apple M3 Pro with Node v24.15.0, a 16 KiB repeated-prefix miss
fell from 987 to 16 µs for Web `string_contains` and from 7,744 to 15 µs
for a packed `str_contains` view. The two helpers use opposite halves of
the i64 for the length. Both now use the same constant-space two-way
search after unpacking. The Web module grew from 4,160 to 4,621 bytes
and the mixed packed module from 2,597 to 3,036 bytes. These measurements
exclude the separate fixed-workspace KMP profile and host execution.

Median ns per call, before → after, with 11 alternating pairs. Each
long trial uses one call per sample and a quarter-length needle ending
in `ê` after a run of `é`. A late hit ends at the last byte. The short
trial uses 10,000 calls per sample. Four warm-up calls precede each series.

| Text / needle bytes | Web miss | Web late | Packed miss | Packed late |
|---|---:|---:|---:|---:|
| 4,096 / 1,024 | 60,083 → 4,042 | 63,709 → 4,542 | 490,208 → 3,917 | 500,917 → 4,000 |
| 8,192 / 2,048 | 238,458 → 8,000 | 237,042 → 8,625 | 1,997,458 → 7,875 | 1,976,542 → 8,625 |
| 16,384 / 4,096 | 986,667 → 15,958 | 986,459 → 17,166 | 7,744,375 → 14,833 | 7,797,625 → 17,042 |

The short hit (`&c=` in `a=1&b=2&c=3`) measured 24 → 19 ns on Web
and 14 → 14 ns packed. The [samples and module hashes](wasm-search.json)
describe one local run including the JS call boundary. Small differences
can reflect engine warm-up or timer noise.

The [driver](wasm_search.mjs) adds one export to a private copy of
each trusted module for worker 46 or 12. It keeps the code section intact.
Each pair passed the same 5,090 byte cases against `Buffer.includes`,
including aliasing, overlap, unaligned ranges and the last byte of the
tested region. The driver compares the 64 KiB input region before and
after each case. Unexpected imports fail. Two Web controls check unresolved
address dispatch with a stub. This does not measure the fallback itself.

## Reproducing the captures

Use the libraries and CLI from `5b0b90a43` (same compiler sources as
`264c64cf6`) and `a76f3b88d`, in that order. From this directory use
the same [capture source](search_capture.rs) for both builds. For each
revision set `deps` to its absolute Cargo dependency directory, `lib`
to its matching semaprax rlib, `spx` to its CLI and `out` to an empty
absolute directory (`before` or `after`). The capture also writes the
[native](NATIVE-SEARCH.md) and [Toolkit](TOOLKIT-SEARCH.md) fixtures.

```sh
rustc --edition 2021 -L "dependency=$deps" --extern "semaprax=$lib" \
  search_capture.rs -o "$out/capture"
(cd "$out" && ./capture)
cat > "$out/eq.spx" <<'SPX'
module string.compare;
@id("app.main") fn main() -> i64 { if "abc" == "def" { 1 } else { 0 } }
SPX
"$spx" build "$out/eq.spx" --target wasm -o "$out/eq"
```

With both output directories under `$scratch`, run

```sh
node wasm_search.mjs "$scratch/before/eq/app.wasm" "$scratch/after/eq/app.wasm" \
  "$scratch/before/packed.wasm" "$scratch/after/packed.wasm"
```
