# Collection callbacks across a package boundary

[SEMAPRAX](src/app.spx) and [AILANG](../pipeline.ail) returned **262668**.
Each program builds the integers from zero up to, but excluding, the
input size. It increments each element, keeps the even values and sums
them with a left fold. Both check each result before returning the sum.

| Elements | Result |
| ---: | ---: |
| 0 | 0 |
| 7 | 12 |
| 1,024 | 262,656 |

## Bundled collection operations

The [bundled consumer](bundled/src/app.spx) now uses the same algorithm
with four imports from `std.list`. The library is included with the compiler.
There is no provider to maintain or vendor. All three callback signatures
contribute to type inference. The application writes the pipeline as

```semaprax
fold(filter(map(range(0, n), increment), even), 0, add)
```

The interpreter, native executable and WebAssembly returned **262668**.
The order probe returned **246**. The first failing callback still selected
addition overflow. Signed, reversed and extreme ranges passed. Spans of
16,777,217 and the entire signed interval failed the range precondition
before allocation. The maximum legal allocation was not exercised.
The alias probe renamed `map` to `transform` without changing the result.

| Bundled project file | UTF-8 bytes | o200k_base | cl100k_base |
| --- | ---: | ---: | ---: |
| Application | 819 | 253 | 253 |
| Test entry | 78 | 24 | 24 |
| Manifest | 254 | 79 | 79 |
| Total | 1,151 | 356 | 356 |

This saves 53 application tokens (17%) and 389 project tokens (52%)
against the independent-provider project below. The AILANG application
still uses 74 fewer tokens. Repeated imports (#3878), declaration IDs
and signature syntax contribute to that difference. These counts exclude
the libraries shipped with either tool. The current pipeline has one
element and accumulator type and pure callbacks (#3879, #3880).

## Original dependency comparison

This local macOS arm64 comparison used SEMAPRAX
[c033ea9e86](https://github.com/wavect/semaprax/commit/c033ea9e86)
and [AILANG 1.10.0](https://github.com/sunholo-data/ailang/commit/819838b64e6dfe24e0d2aeba010c2f64966ff70c).
The AILANG executable used `std/list` and IO for printing. We ran it
offline in a private directory. The SEMAPRAX interpreter, native
executable and generated WebAssembly under Node 24.15.0 agreed.
These observations measure results and source size. They do not rank
execution speed.

The [provider](provider.spx) is a separate package. The consumer imports
three ordinary generic functions by stable ID and passes its own named
functions. The [Project program linker](../../../../docs/PROJECT-PROGRAM-V1.md)
checks the joined program. The callbacks and owned vectors stay inside
it. The Web page exports the main entry. This exercise does not expose
a callable foreign ABI. That revision rejected lock and
instance commands with `SPX-G172`. The [joined program commands](../../../../docs/PROJECT-PROGRAM-V1.md#lock-and-inspect-a-joined-program)
now cover both consumers (#3872, #3873).

## Source cost

These counts include whitespace and final newlines. Each file was
encoded separately with tiktoken 0.12.0. Generated subjects, build
products and the comparison harness are excluded.

| File | UTF-8 bytes | o200k_base | cl100k_base |
| --- | ---: | ---: | ---: |
| AILANG program | 544 | 179 | 179 |
| SEMAPRAX consumer | 1,001 | 306 | 306 |
| SEMAPRAX provider | 1,151 | 320 | 320 |
| SEMAPRAX test entry | 78 | 24 | 24 |
| SEMAPRAX manifest | 320 | 95 | 95 |

AILANG used 127 fewer application tokens. Its standard library supplies
range construction and all three adapters. The SEMAPRAX consumer builds
a vector explicitly, uses persistent IDs and names the scalar substitution
on each adapter. Providing the dependency and project files brings its
total to 745 tokens. See #3874, #3876 and #3877.

## Focused reproduction

From the repository root, set `SPX` and `AILANG` to trusted executable
paths and `TMPDIR` to private scratch. Run each check separately. The
token check needs the two encodings in a local tiktoken cache.

```sh
D=benchmarks/cross-language-v1/ailang/pipeline
python3 -B "$D/check.py" --compiler "$SPX" --bundled --case matched
python3 -B "$D/check.py" --compiler "$SPX" --case matched
python3 -B "$D/check.py" --ailang "$AILANG"
python3 -B "$D/check.py" --tokens
```

With `--bundled`, use `alias`, `bounds`, `limit` and `overflow` for the extra
range and import checks. An inconsistent inferred callback signature gives
`SPX-T225`. Both versions support `order`, `failure`, `wrong` and
`effect`. A decimal fold gives 246, so reversing the kept items changes
the answer. The failure control overflows on input 1 before it can
divide by zero on input 2. All three engines selected addition overflow.
With explicit type arguments a wrong return type was refused with `SPX-T205`. An effectful reference
was refused with `SPX-T202` before it could print (#3875).

The [linked HIR test](../../../../tests/project/generic_callback_dependency.rs)
checks the concrete template and target identities, compatible signatures,
empty effects, graph replay and rejection of a modified target.
