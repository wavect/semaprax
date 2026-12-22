# Reproduce the six execution paths

Read the [results and scope](../../../docs/INTENT-TARGETS-REVIEW.md).
Run only on trusted, stable local inputs. This driver executes generated
programs with the operator's privileges. It creates private directories
under the selected scratch directory. Keep the toolchain and its caches
on the same external volume.

## Prepare

Follow the [first study](README.md#inputs) to build the pinned Go compiler
from [Intent c8933f0](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/README.md), prepare a SEMAPRAX debug build,
and set `PY`, `INTENT`, `SCRATCH`, `NODE`, `Z3`, `GO` and the offline
tokenizer cache. The second driver does not run Thera. Set `RUSTC` and
`CLANG` to absolute paths for a local Rust compiler and Clang driver with
the platform linker and SDK. The archived run used Darwin arm64. The
Node runtime must support BigInt WebAssembly parameters and returns.

## Compare

```sh
t=benchmarks/cross-language-v1/intent
set -- --compiler "$CARGO_TARGET_DIR/debug/semaprax" --intentc "$SCRATCH/intentc" \
  --node "$NODE" --z3 "$Z3" --rustc "$RUSTC" --clang "$CLANG" \
  --upstream "$INTENT" --scratch "$SCRATCH"
"$PY" -I -B "$t/targets.py" "$@" > "$SCRATCH/targets.json"
"$PY" -I -B "$t/targets.py" "$@" --verify "$SCRATCH/targets.json" > "$SCRATCH/repeat-targets.json"
cmp "$SCRATCH/targets.json" "$SCRATCH/repeat-targets.json"
```

The [driver](targets.py) derives four provider pairs from the first study.
Each pair has one legal input and two neighboring controls. The solver
runs on the center call. For every argument the Intent entry prints
the return value. The driver compiles the emitted Rust with `rustc`,
runs emitted JavaScript with Node, then instantiates the import-free bare
Wasm module with Node and calls its exported `step` directly. A successful
Rust or JavaScript process must print exactly one signed decimal integer.
Failures must match the runtime's contract error and process status.
Bare Wasm must return an i64. Changed behavior requires reviewing the
[archived expectations](test_targets.py).

SEMAPRAX executes the [backend matrix](../../../scripts/verification_audit/MATRIX.md)
on the provider and runs the [result substitution check](../../../docs/PROPERTY-MUTATIONS-V1.md)
with a checked entry added. Each full matrix is regenerated for exact
verification and a compact result. Each mutation verdict must expand to
the original full report. Counts cover distinct observations once, even
when the driver reruns a command to verify it.

The [archive](targets.json) binds the scripts and directly selected binary
files. The native build ID, transitive libraries, SDK, Python installation
and linker environment are outside this comparison. Rebuilds can change
tool hashes. Compare two runs of a single build before comparing results
with a different build.

## Offline and package checks

```sh
"$PY" -I -B -m unittest discover -s "$t" -p test_targets.py -v
"$PY" -I -B -m unittest discover -s "$t" -p test_intent.py -v
```

To exercise the upstream package workflow separately, put the same Go
executable on `PATH`. The registry test serves temporary packages on a
loopback port, stops the server and checks offline operations. Confirm it
ran without a skip. The SEMAPRAX fixture uses local package subjects.

```sh
export GOFLAGS=-p=1 GOPROXY=off NO_PROXY=127.0.0.1
(cd "$INTENT" && "$GO" test -count=1 -parallel 1 -v -run '^TestRegistryPackageWorkflow$' ./cmd/intentc)
(cd "$INTENT" && "$GO" test -count=1 -parallel 1 -v -run '^Test(Lockfile.*|AnyFailuresDivergence|RegistryArchiveRejectsUnsafeEntries)$' ./internal/compiler)
cargo test --config profile.test.package.semaprax.codegen-units=128 -j 1 --offline --locked -p semaprax --test project -- dependency_resolution_v1 --test-threads=1
```
