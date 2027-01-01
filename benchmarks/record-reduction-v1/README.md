# Copy record reduction v1

The [local sample](macos-arm64.json) used a profiling-enabled development
compiler on an Apple M3 Pro. It was built during the f25c75d56b batch before
the non-Unix CLI guard. The file pins the binary and workload hashes.
Two repetitions of one and eleven rounds give these warm estimates in ms
per round. Small differences can be noise.

| Target | Rows | Staged | Fused | Hand loop | Staged / fused |
| --- | ---: | ---: | ---: | ---: | ---: |
| interpreter | 1000 | 25.042 | 23.897 | 24.066 | 1.05× |
| native | 200000 | 4.137 | 3.111 | 3.207 | 1.33× |
| wasm | 200000 | 5.011 | 3.740 | 3.642 | 1.34× |

The native counter saw one 3,200,000-byte request per staged round and zero
in the fused and hand loops. Native text fell from 14,460 to 12,624 bytes
with fusion. All targets agreed on the arithmetic and short-circuit controls.
The interpreter used fewer rows, so compare only within a row.

Each program prices a `Vec` of three-field Copy records through a pure function
that builds and matches a three-case variant, then sums the results.

| Program | Kernel |
| --- | --- |
| [`staged.spx`](staged.spx) | Maps through a callback into a second record vector, then sums that vector |
| [`fused.spx`](fused.spx) | `map_sum`: one pass, same callback, no second vector |
| [`loop.spx`](loop.spx) | The pass of `fused.spx` by hand, with a direct call |

Everything outside the kernel markers is identical, and the test checks this.
Staged against fused compares a vector and second pass with the deferred-failure
checks in the fused pass. Fused against loop compares a callback spelling with
a direct call; it does not establish that the generated code retains indirect
dispatch. All three use the variant, so its own cost is not isolated.

The fusion is ordinary checked source. The compiler does not fuse anything.

## Arithmetic failure order

Map-then-sum runs every transform before its first addition. A simple fused
loop would report a sum overflow at row 1 even if a later transform fails, which
is a different failure. `map_sum` tests whether each addition fits. If one does
not, it holds that addition back, transforms the remaining rows, and then
performs it, so it fails as before. The hand loop does the same. This check is
part of their timings.

| Control | Must report |
| --- | --- |
| `sum-overflow` | Addition overflow, although a later negative amount would bring the sum back |
| `late-transform-overflow` | The multiplication in the last row, not the earlier addition |
| `short-circuit` | Success: `quantity > 0 &&` protects a division by zero |
| `empty`, `single`, `generated` | The sum and the number of billed rows |

The failure-order argument concerns arithmetic after the input vector exists
and assumes that the staged intermediate allocation succeeds. The staged
version can fail on that allocation before a transform; the fused versions do
not allocate it, so they do not have the same resource-failure behavior.

This method needs a reduction whose failure can be predicted, here a checked
`i64` sum. It does not work for an arbitrary fallible reducer callback. It also
assumes a pure transform. The order of effects is outside this benchmark.

## Run

The test uses small inputs. Without `SEMAPRAX` it checks only the oracle and
the program texts.

```sh
TMPDIR="/Volumes/Extreme SSD/Semaprax/tmp" SEMAPRAX=target/release/semaprax \
  SEMAPRAX_RECORD_TARGETS=native,wasm,interpreter \
  python3 benchmarks/record-reduction-v1/test_measure.py
```

The measurement, with an output file that does not exist yet:

```sh
python3 benchmarks/record-reduction-v1/measure.py \
  --semaprax target/release/semaprax --commit "$(git rev-parse HEAD)" \
  --profile release --target native --target wasm --target interpreter \
  --scratch "/Volumes/Extreme SSD/Semaprax/tmp" \
  --output /path/to/record-results.json
```

Native and Wasm use 200,000 rows and 201 rounds. The interpreter uses 1,000
rows and 11 rounds, so do not compare its times with the others. `--quick` uses
1,000 rows everywhere.

## What is recorded

- **Warm time**: `(median of N rounds - median of 1 round) / (N - 1)`. This
  estimates and subtracts startup and input generation; it can retain noise
  from either sample. On Wasm it can include engine tier-up.
  A ratio is `null` when noise makes a difference nonpositive.
- **Native allocations**: heap requests and bytes for one extra round, counted
  by a preloaded library in separate untimed runs. The test expects one request
  for staged and none for the other two.
- **Wasm allocations**: not available as a count, because the module can
  allocate vectors in its own memory. The record has the vector requests that
  reach the host and the final linear memory size instead.
- **Interpreter allocations**: not available. Its heap use is not the program's.
- **Code size**: the native code section (`null` if `size` cannot report it) and
  file, or `app.wasm` and its loader. Each program is a separate artifact, and
  sizes include the shared code and runtime. The interpreter has no artifact.

Every run must match a Python oracle or the measurement stops without output.
The compiler revision and build profile are claims by the caller.
The recorded clang version and checkout flags do not authenticate the tool and
flags that built the compiler or its generated executables.

## Unsupported, not slow

Function values take and return Copy scalars only. The runner confirms that
`fn(Row) -> i64` and `fn(i64) -> Row` are refused with `SPX-T287`. The callback
here therefore takes the three fields as arguments, and `map_sum` is written for
this record type. The generic helpers in `std.list` do not accept record
elements either. No timing here describes those combinations.

## Limits

- The process limits and sampling are those of the
  [matrix runner](../matrix-multiply-v1/README.md#limits), which this runner
  imports. A change to that file changes this benchmark; its digest is recorded.
- The allocation counter supports macOS and glibc Linux and needs `clang`.
- One record shape, one transform and one data distribution are measured.
  Results do not transfer to other shapes or hosts.
