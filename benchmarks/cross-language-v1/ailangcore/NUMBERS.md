# Reproduce the signed arithmetic and entry source study

Read the [findings](../../../docs/AILANGCORE-NUMERIC-REVIEW.md) or inspect
[numbers.json](numbers.json). The offline tests require Python 3.13,
tiktoken 0.12.0 and local caches for o200k_base and cl100k_base.
Run from the repository root with `PY` set to the absolute interpreter path.

```sh
t=benchmarks/cross-language-v1/ailangcore
"$PY" -B -I -m unittest discover -s "$t" -p test_numbers.py -v
```

## Repeat the live comparison

Use the trusted, private macOS arm64 scratch and tool paths from
[the earlier study](TEXT.md#inputs-and-commands). Supply the matching
SEMAPRAX executable and development library from the same checkout.
The Rust helper uses the library built with abort on panic. If necessary
build that library with
`CARGO_PROFILE_DEV_PANIC=abort cargo build --locked -j1 -p semaprax --lib`.
Use a fresh scratch directory. Run each step separately.

```sh
t=benchmarks/cross-language-v1/ailangcore
export TMPDIR="$SCRATCH"
rustc --edition=2021 -Cpanic=abort \
  --extern semaprax="$CARGO_TARGET_DIR/debug/libsemaprax.rlib" \
  -L dependency="$CARGO_TARGET_DIR/debug/deps" "$t/emit_entry.rs" -o "$SCRATCH/emit"
set -- --node "$NODE" --archive "$SDK_ARCHIVE" --upstream "$AILANG" \
  --compiler "$SPX" --emit "$SCRATCH/emit" --scratch "$SCRATCH"
"$PY" -B -I "$t/number_study.py" "$@" > "$SCRATCH/first.json"
"$PY" -B -I "$t/number_study.py" "$@" --verify "$SCRATCH/first.json" > "$SCRATCH/again.json"
cmp "$SCRATCH/first.json" "$SCRATCH/again.json"
```

With identical inputs, binaries and OS, pass `--verify "$PWD/$t/numbers.json"`
to check the archived bytes directly. Toolchain changes and different
build paths can change the hashes. Review the differences before replacing
evidence. The pinned checkout must be clean. The driver checks the SDK
archive digest before extraction, restricts SDK commands with
[sandbox-exec](sdk.sb), and times out each subprocess. It executes only
commands selected by the live invocation. No external service is needed
with the inputs and tokenizers already present.

## What is compared

[The driver](number_study.py) compares the pinned manifest rows with
the named top-level exports and definitions using their current spelling.
This check is specific to those two modules. The SDK and source checkout
must agree byte for byte on number, math, str and core. Imported probes
use copies of those released number, str and core files. A successful
build must emit AiBC1. Each program runs under the bundled native,
WASI and Emscripten VMs. The latter two use Node and [the same
adapter](invoke.mjs) as the preceding studies. Each outcome matches a
predeclared triple of exit, stdout and stderr. An unexpected compiler
refusal aborts collection before a report is printed.

[The integer driver](quotients.py) checks full signed integer output
and the native diagnostic for each invalid operation. The generated Web
facade supplies its own semantic status. The Node runner selects exit 1
on such failures. The text study uses a different, internal entry route.
[The emitter](emit_entry.rs) checks the authenticated Project, hands its
resolved entry to the C and Core Wasm emitters, and writes the outputs
only after successful recheck. Clang builds the native executable.
[The private Wasm host](static.mjs) checks the immutable memory interval,
checked arithmetic and the result type. It refuses allocating calls.
This does not extend the public Wasm binding profile.

The [tests](test_numbers.py) verify the stored digest and inputs,
recompute source costs, check arithmetic identities, and reject changed
or missing outcomes. The live replay separately regenerates artifacts.
For focused checks of the new source modules see [rounding](../../../examples/ratio-rounding-project/README.md),
[decimal input](../../../examples/signed-decimal-project/README.md)
and [linked division](../../../proofs/darwin-division/README.md).
