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
the libraries shipped with either tool. The measured pipeline used one
element and accumulator type. Effectful callbacks remain open (#3880).

## Different element and accumulator types

Run the following from the repository root with an absolute compiler path.

```sh
python3 -IB benchmarks/cross-language-v1/ailang/pipeline/heterogeneous.py --compiler "$SPX"
```

The consumer imports `map_to` as `convert_items` and `fold_into` as
`reduce_items`. It converts four integers to booleans and folds the results
into the integer 1010 to expose order changes. It also checks the count,
an empty input, failure on the fourth element, incompatible signatures
and partial or surplus type lists. These are conformance checks outside
the token comparison above (#3879, #3920).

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

## Reduce a boolean list counterexample

Both [flags.spx](flags.spx) and [flags_test.ail](flags_test.ail) deliberately
claim that every list has fewer than three elements. From this directory,
use an absolute SEMAPRAX compiler path.

```sh
"$SPX" properties flags.spx --seed 7 --max-cases 64
ailang test --seed 7 flags_test.ail
```

With seed 7, AILANG 1.10.0 (819838b) reported `[true, true, false]`
on its first case, reproduced twice. Its test command exited 1 as expected.
SEMAPRAX tried seven fixed inputs first and found a failure on case eight.
The bulk report returned `[false, false, false]`. Use `--strict` to make
the SEMAPRAX command exit 1 on an observed failure.

Both witnesses have the shortest failing length. SEMAPRAX also tries
replacing each true value with false while keeping the failed clause.
The tools have different generators, so equal seeds do not imply identical
starting lists. This comparison measures a single reported example and
gives no general speed or coverage ranking. The [focused tests](../../../../tests/property_tests_v1/bool_vectors.rs)
check the reduction budget, ownership modes, deterministic output and
source replay (#3923).

## Inspect a locked pipeline

[locked.py](locked.py) uses the external provider and checks that two
compilers print identical lock verification and first `gc.map` instance
pages. It also checks the provider view and refuses a different in-range
version under the old lock and a corrupted subject. On macOS, set
`TMPDIR` to a private scratch directory and run
`python3 -IB locked.py /absolute/before /absolute/after` from this directory.

Local observations on Apple silicon with unoptimized development binaries
and one build job are below. The baseline was a0a8c639f8. The second
compiler reused the coordinate that the same invocation verified while
resolving the project. Each measurement used a new process. The order was
baseline, new, new, baseline on the same files. No system cache was flushed.
The first observation for each compiler follows fixture preparation.
Peak RSS is the larger of each pair from macOS `time -l`.

| Command | Baseline first / repeat (ms) | New first / repeat (ms) | Baseline / new peak RSS (bytes) |
| --- | ---: | ---: | ---: |
| lock --verify | 1590.68 / 1506.67 | 1463.01 / 1419.85 | 73318400 / 72990720 |
| package instances | 1560.83 / 1562.48 | 1491.97 / 1399.09 | 73482240 / 73138176 |

The joined evidence builder made one direct subject replay per external
package in the baseline and now makes zero. These counts follow from the
loop in [evidence.rs](../../../../src/project/program_link/evidence.rs).
The loader still verifies each subject on each admission attempt. The
resolver independently checks the requested targets. In both measured
compilers the scalar attempt and joined fallback loaded separately. Two
observations cannot establish a general speedup or a cold disk result (#3882).

The fallback now takes the held inputs of the scalar attempt. The rows above
predate that change. To measure it, run `locked.py` with compilers built
before and after it. From the repository root, this local test prints the
direct subject replays and the time of both routes inside one process:

```sh
cargo test --locked -p semaprax --lib measure_joined_input_reuse -- --ignored --nocapture --test-threads=1
```

The printed count excludes the resolver's own replay for each target.

### Reusing the held inputs in one command

A second local comparison used the same driver, process order and Apple
silicon debug profile. The baseline had the instance v2 changes in
`47e0f81632` before the editor shadowing fix. The comparison build
included the input handoff from `a8fff3fab3` on top of `23ba814c6c`.
Both measured binaries preceded the final source binding refresh.
No disk cache was flushed. Each column gives the first then the repeat
process time. Each process starts without a prior command's authority.

| Command | Reload ms | Reuse ms | Peak RSS bytes, reload / reuse |
| --- | ---: | ---: | ---: |
| lock --verify | 1415.14 / 1355.08 | 746.82 / 746.18 | 73285632 / 73056256 |
| package instances | 1342.48 / 1445.51 | 828.75 / 846.05 | 73646080 / 74072064 |

The outputs matched byte for byte. Replacing the subject with version
1.0.1 under the same name and corrupting its bytes both led to refusals.
The lock remained unchanged. For one subject the two acquisition paths
now share one direct verification. The expected count falls from two
to one, excluding the resolver's own checks. The test-only counter and
mid-command replacement test were not run in this measurement.

A separate local profiling run counted two direct subject replays for the
scalar refusal followed by separate joined loading, one for a joined lock
with the handoff and one for the instance query. Replacing the subject
during the callback returned `SPX-J102` when reading and `SPX-J103` on
the publication route. The existing lock stayed byte-identical.

```sh
cargo test --locked -p semaprax --features unstable-workflow-profiling --test project -- generic_callback_joined_handoff_replays_once generic_callback_program_lock_replays_and_detects_drift --test-threads=1
```

## Grouped imports

The [grouped application](grouped.spx) names each stable ID and alias under
one provider. Formatting this source in a scratch copy of `bundled` produced
the original application byte for byte. The interpreter returned `262668`.
Run `python3 -IB check.py --tokens` with the offline tiktoken cache.
Both cl100k_base and o200k_base gave the following counts.

| Source | Application bytes | Application tokens | Tokens with manifest and test entry |
| --- | ---: | ---: | ---: |
| AILANG | 544 | 179 | 179 |
| SEMAPRAX bundled, explicit | 819 | 253 | 356 |
| SEMAPRAX bundled, grouped | 722 | 231 | 334 |

Grouping saves 22 authored tokens. The canonical files keep the explicit
form. AILANG uses fewer tokens in this comparison.
