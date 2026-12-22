# What can the released AILANG integer readers decode?

The [local capture](local.json) covers the macOS arm64 release of
[sunholo-data/ailang v1.2.0](https://github.com/sunholo-data/ailang/releases/tag/v1.2.0).
This is a fixed release study. The [design](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/design_docs/planned/v1_2_0/m-binary-integer-readers.md#L73-L110)
describes 24 entry points. We checked each name by importing and calling it
in a separate module. The [array exports](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/std/array.ail#L182-L206)
expose four, all little-endian.

| Type | Packed | Column |
| --- | --- | --- |
| Signed 64-bit | `decodeI64LE` | `decodeI64LEStrided` |
| Unsigned 32-bit | `decodeU32LE` | `decodeU32LEStrided` |

The [builtin registry](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/builtins/array_codec.go#L20-L52)
marks these functions pure and experimental. It installs four callbacks
with one or four arguments. The [bytecode adapter](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/bytecode/builtin_adapt.go#L177-L204)
selects callable pure builtins with compatible signatures. The
[VM parity test](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/vm/builtins_array_codec_test.go#L12-L40)
names the four adapted operations. The two execution paths can share
implementations. We use Python byte slicing and arbitrary-precision
integers to compute independent expected values and bounds.

The other 20 names generated `IMP010`. The control `std/bytes.byteAt`
checked successfully. A missing import shows why suggestions need review.
For `decodeI32LE`, the checker suggested `decodeF32LE`. On a disposable copy
`check --json --fix` renamed the import only. The command exited 1, and
a fresh check reported the original call was undefined. A float decoder
would also interpret identical bytes differently. We never executed the
changed source. The capture records the original diagnostic in
`imports.decodeI32LE.result` and the changed text and both checks in
`repair`.

## Workloads

[The driver](measure.py) checks complete programs. Each program builds
a byte sequence with `fromInts` and returns the decode result directly.
The fixtures include the signed minimum and maximum, unsigned values
above the signed 32-bit range, empty and truncated buffers, nonzero
offsets and padding between rows. The strided cases distinguish an empty
column at the end of the buffer from a start past the end. Stride must
be at least the word width even with zero rows. A single last word
admits stride 2⁶³−1. A two-row request with that stride fails safely.

The 28 programs ran in three modes, plain `run`, `run --bytecode`, and
`run --bytecode --strict-bytecode`. All 84 invocations matched the
independent reference. Per mode, ten programs produced `Ok` and eighteen
returned `Err`. Both values exit 0. Inspecting only the exit status would
therefore miss every rejected layout. Strict bytecode serves as a control
against silently falling back to ordinary evaluation.

| Entry | UTF-8 bytes | o200k_base | cl100k_base |
| --- | ---: | ---: | ---: |
| Signed i64 packed endpoints | 282 | 137 | 138 |
| Unsigned u32 packed endpoints | 218 | 89 | 90 |
| Two i64 rows with one padding byte | 253 | 111 | 112 |
| Two u32 rows with one padding byte | 221 | 87 | 88 |
| All 28 decoder programs | 6,630 | 2,746 | 2,774 |

Costs include the complete module, import declarations, decimal input
bytes, return type, call and final newline, counted once per source. They
exclude the import-only audit, dependencies, execution output and host
adapter. No inference about bulk throughput or comparative source costs
follows from these small fixtures.

## Reproduce

Use the [release archive](https://github.com/sunholo-data/ailang/releases/download/v1.2.0/darwin.arm64.ailang.tar.gz)
with SHA-256 `d93f8e9ac2de60155e51e5bbe69eed1d52419925966dbb7bf0f8709185ae8fba`.
Set `AILANG` to the extracted executable and `UPSTREAM` to the
[release source](https://github.com/sunholo-data/ailang/tree/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d).
Use absolute paths and private scratch space. Python 3.13 with
tiktoken 0.12.0 and the `o200k_base` and `cl100k_base` vocabularies cached
in `TIKTOKEN_CACHE_DIR` reproduces the source counts. Run from the repository root.

```sh
D=benchmarks/cross-language-v1/ailang/integers
set -- --ailang "$AILANG" --upstream "$UPSTREAM" --scratch "$SCRATCH"
"$PYTHON" -B -I "$D/measure.py" "$@" > "$SCRATCH/first.json"
"$PYTHON" -B -I "$D/measure.py" "$@" --verify "$PWD/$D/local.json" > "$SCRATCH/replay.json"
cmp "$SCRATCH/first.json" "$SCRATCH/replay.json"
"$PYTHON" -B -I -m unittest discover -s "$D" -p test_measure.py -v
```

The [sandbox profile](run.sb) denies network access, restricts writes
to the scratch fixture and the null device, and restricts data reads
under the user and external volume roots. The driver checks the binary
and six input files before and after the probes. It refuses an unexpected
exit, timeout, diagnostic or changed source outside the explicit repair.
The offline tests require only the checkout and cached tokenizers.
No AILANG source checkout is built.
