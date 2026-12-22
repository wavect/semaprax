# Check integer boundaries across four execution paths

Use this local experiment when a change could affect a checked conversion,
an integer failure, the order in which operands fail, or a function in
[std.num](../../std/num/src/num.spx). The independent [Python
oracle](corpus.py) computes expected integers using arbitrary precision
and selects explicit failure domains and codes. It compares all four
observations to that expectation. Agreement among backends alone cannot
hide a shared error.

[AiLangCore issue 184](https://github.com/AiLangCore/AiLang/issues/184)
raises a practical question about what an inventory of exported names
can establish. Its description reflects an earlier state of the library.
The [inspected math source](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/src/std/math.aos)
exports `halfFloor`, `divFloor` and `subAbs`. This tool exercises SEMAPRAX
behavior, without assuming that those AiLang functions have the same
domains or failure semantics.

## Read the result

The [local macOS ARM64 run](local.json) observed 340 results across three
modules. All four paths matched 54 returned values, 14 arithmetic
failures, 13 conversion failures and four contract failures each.

| Module | Cases | Checks |
| --- | ---: | --- |
| `widths` | 28 | Portable unsigned 64-bit `usize` at both sides of 2^63 and at 2^64 − 1, zero multiplication, overflow beyond 2^64 − 1, unsigned comparison, checked conversions and byte limits |
| `evaluation` | 26 | Signed `i32` and `i64` remainder, MIN % −1, division by zero in a remainder, paired binary and argument failures, skipped and forced boolean operands |
| `library` | 31 | All 15 functions in the checked-in `std.num` source, with Euclidean division, sign, parity, power, logarithm, digit count, GCD, square root and invalid arguments |

For example, `numeric.args_0` calls `choose(i64_from_u8(u8_from_i64(256)), (1 % 0))`.
The conversion fails first with `semaprax.convert.v1|1`. Reversing the
arguments in `numeric.args_1` selects `semaprax.arithmetic.v1|6`. The
corresponding lazy cases require a value when the offending expression
is skipped. The [integer profile](../../docs/INTEGER-NUMERIC-PROFILE-V2.md)
defines the signed remainder and conversion behavior.

## Reproduce

Use the repository root, an existing private absolute `SCRATCH` directory,
and a private `CARGO_TARGET_DIR` under this checkout's `target`. Set `LIB`
to the absolute `libsemaprax-*.rlib` path from a matching focused compiler
build under `$CARGO_TARGET_DIR/debug/deps`. Select trusted absolute paths
`PY` for Python 3.13, `CLANG` for Clang and `NODE` for Node.js. The recorded
run used the development library, Apple Clang via `/usr/bin/clang` and Node
24 on this Mac. Run one step at a time.

```sh
export TMPDIR="$SCRATCH"
t="$PWD/scripts/numeric_review"
rustc --edition=2021 --extern semaprax="$LIB" \
  -L dependency="$CARGO_TARGET_DIR/debug/deps" "$t/observe.rs" -o "$SCRATCH/observe"
set -- --helper "$SCRATCH/observe" --clang "$CLANG" --node "$NODE" --scratch "$SCRATCH"
"$PY" -I -B "$t/review.py" "$@" --full > "$SCRATCH/first.json"
"$PY" -I -B "$t/review.py" "$@" --verify "$SCRATCH/first.json"
"$PY" -I -B "$t/review.py" "$@" --verify "$SCRATCH/first.json" --focus numeric.args_0
"$PY" -I -B "$t/test_numeric.py" -v
```

Every live invocation builds all three modules from the local sources.
The default summary contains the full receipt's digest, case count,
mismatch count and first mismatch. `--focus` adds one exact stable ID's
expression, expectation and observations. `--full` returns all cases.
The recorded outputs used 171 bytes for the summary, 442 with the
`numeric.args_0` witness and 22,838 for all cases. `--max-bytes N` limits
the complete response, including its newline, to at most 1 MiB. The
exit status is 0 for agreement, 1 for a mismatch, or 2 for refusal.
Refusal includes a missing tool, timeout, malformed result, insufficient
budget, unknown ID or stale receipt. To inspect differences after a
failed `--verify`, rerun with `--full` alone.

## Evidence boundary

The [helper](observe.rs) checks parse, verification, HIR resolution,
canonical formatting and graph equality before running the canonical
module. The library module appends test functions to the real source.
It bypasses package resolution. The reference interpreter validates its
source-bound envelopes. [Native probes](native.c) invoke the emitted
C11 functions at O0 and O2 and check that failure leaves an output
sentinel intact. [Node](web.mjs) instantiates the generated Core Wasm
through its public scalar bindings. Splitting native compilation and
linking gives each object a stable relative name. In the initial
single-step Darwin O0 build, temporary object names varied and repeated
builds produced different executable bytes.

Replay compares the entire newly generated receipt byte for byte.
It takes no command, source path or tool selection from the supplied
receipt. The receipt binds the helper and tool binaries, driver sources,
library, generated source, canonical source, graph, C, object files,
native executables, Wasm, JavaScript and observations. A different
toolchain or helper build can change those bytes. The offline tests
check the recorded expectations, coverage and rejection controls.
They do not rerun or authenticate the toolchain. Trust the selected
executables, private scratch and host environment independently.
These are finite local observations. They provide no universal backend
proof, browser result or comparative execution-speed claim.
