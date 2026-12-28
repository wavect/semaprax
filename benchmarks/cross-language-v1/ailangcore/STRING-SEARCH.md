# SEMAPRAX Web string search (#3157)

On a 16,384-byte text with a long repeated prefix and no match, the median
`find` call fell from 22,516,583 ns to 29,208 ns. This local comparison
measures two SEMAPRAX Web host implementations under Node v24.15.0.
It contains no AiLang timing.

The earlier [runtime](../../../src/wasm/browser_runtime.js) at
`72ea5047147825a4eaca89725d43e0b6dbbfd654` compared candidate starts
byte by byte. At `d6018c9b158ac52a962d03313a9a1f603a4c346f`, both
`spx_string_find_v2` and `spx_string_contains_v1` use the same two-way
byte search. The [raw receipt](string-search.json) records the SHA-256
of each input template in `before` and `after`, plus every timed sample.

## Median nanoseconds per host call

| Text bytes | Needle bytes | Match byte offset | find before | find after | contains before | contains after |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 4,096 | 1,024 | miss | 1,412,583 | 7,750 | 1,547,125 | 8,333 |
| 4,096 | 1,024 | 3,072 | 1,548,958 | 9,625 | 1,465,750 | 9,459 |
| 8,192 | 2,048 | miss | 5,980,666 | 16,667 | 5,521,000 | 14,500 |
| 8,192 | 2,048 | 6,144 | 5,662,542 | 17,083 | 5,490,542 | 16,500 |
| 16,384 | 4,096 | miss | 22,516,583 | 29,208 | 21,938,375 | 28,791 |
| 16,384 | 4,096 | 12,288 | 22,398,417 | 33,791 | 21,906,583 | 32,750 |

The [driver](string_search.mjs) fills the text with `é`. The needle is a
quarter as long and ends in `ê`. Changing the final character of the text
to `ê` places the only match at the last possible start. The receipt's
`expected` is the byte index or −1 for both rows of each pair. The driver
checks that `find` from zero writes this index with status zero and that
`contains` returns 1 for a match or 0 for a miss.

Each operation and input gets four warmups and eleven timed calls per
runtime, alternating which runtime goes first. The median is the sixth
sorted sample. The timer wraps one host call with existing handles.
Compilation, input copies, first UTF-8 validation, result checks and drops
are outside the timing. These repeated-prefix cases stress repeated
comparisons. They cannot establish typical speedups, browser timings,
whole-program cost or a complexity bound.

## Correctness controls and replay

Both runtimes face the same 4,961 text and needle pairs and 79,626 starting
offsets. The driver exhausts binary words through lengths six and four,
adds periodic inputs and generates 1,000 seeded cases including Unicode
and NUL. Node Buffer operations supply the byte oracle, including empty
needles and starts inside a multibyte character. Out-of-range starts must
return 23 without changing the result slot. Separate checks cover dropped
handles and malformed UTF-8 in either operand.

From the repository root, set `scratch` to an empty writable directory.
Use only trusted templates because the driver imports them as JavaScript.

```sh
git show 72ea5047147825a4eaca89725d43e0b6dbbfd654:src/wasm/browser_runtime.js > "$scratch/before.js"
git show d6018c9b158ac52a962d03313a9a1f603a4c346f:src/wasm/browser_runtime.js > "$scratch/after.js"
node benchmarks/cross-language-v1/ailangcore/string_search.mjs "$scratch/before.js" "$scratch/after.js" > "$scratch/search.json"
```

Compare template hashes, case counts and expected results with the receipt.
Timing samples vary by machine, engine and load.

## Text Toolkit replay (#3165)

For `build --target web --profile text-toolkit-v1`, use the trusted
`toolkit.mjs` and sibling `toolkit.wasm` captured by `search_capture.rs`
from each compiler library in separate directories. The capture uses
`emit_text_toolkit_module` for the same selected export on both revisions.

```sh
node benchmarks/cross-language-v1/ailangcore/string_search.mjs --toolkit \
  "$scratch/before/toolkit.mjs" "$scratch/after/toolkit.mjs" > "$scratch/toolkit-search.json"
```

The driver authenticates each module through its own loader and checks that
two calls to `app.main` return byte offset 2. A measurement copy exposes the
private arena factory to the same byte oracle and timing loop as above.
The host validates UTF-8 when it mints each literal. Dropped tokens must
poison a later use, and every valid pair must settle without live owners.
The recorded hashes identify the two loaders. This measurement excludes
the frozen internal String v1 and Copy Variant hosts.

See the [Toolkit results](TOOLKIT-SEARCH.md), [resident and packed
Wasm measurements](WASM-SEARCH.md) and [native owner and view
results](NATIVE-SEARCH.md) for the other routes, including regressions.
