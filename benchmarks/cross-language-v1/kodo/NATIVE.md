# Opt-in native comparison

This local experiment executes two toolchains and their generated programs.
Use trusted binaries and a disposable work directory. Supply existing local
tools explicitly. No normal SEMAPRAX build needs a Kōdo checkout or tool.
The upstream object is fixed at
[`a39961b`](https://github.com/rfunix/kodo/tree/a39961b478b0b7999ef19307e6844f2fc1f9c81a).
`verify.upstream` reads Git blobs with replacement objects disabled.
The caller is responsible for matching the toolchain build to that source.
Hashes identify the observed executables and archive, without attesting
the build process.

## Inputs and commands

Use Python 3.11+, an absolute `TMPDIR` on a volume that permits execution,
and the absolute paths below. The local Kōdo build used a separate target
directory, a pre-populated Cargo cache, no default network access during
compilation and `cargo build --offline --locked -j1 -p kodo_runtime -p kodoc`.
The local dev profiles had debug info and incremental compilation disabled.
The upstream `z3-sys` dependency used Z3 4.15.4 headers and library from a
private installation. Point `Z3_SYS_Z3_HEADER` at the header and
`Z3_LIBRARY_PATH_OVERRIDE` at the library directory if needed. Omit
`--z3-library` when the loader already resolves Z3.

```sh
cd benchmarks/cross-language-v1/kodo
python3 -I -B native_pairs.py baseline --kodo "$KODO" \
  --kodoc "$KODOC" --runtime "$KODO_RUNTIME" --z3-library "$Z3_DYLIB"
python3 -I -B native_pairs.py floor --kodo "$KODO" --compiler "$SPX" \
  --kodoc "$KODOC" --runtime "$KODO_RUNTIME" --z3-library "$Z3_DYLIB"
python3 -I -B native_pairs.py latency --kodo "$KODO" --compiler "$SPX" \
  --kodoc "$KODOC" --runtime "$KODO_RUNTIME" --z3-library "$Z3_DYLIB"
```

`baseline` builds each original Kōdo solution and compares stdout byte
for byte including final LF. A nonzero exit, stderr from the program,
missing executable, timeout or wrong stdout fails the run. The empty
working directory, temporary home and restricted process environment
reduce incidental inputs. They do not form a sandbox. The local measurements
also used a macOS sandbox denying network and user-home reads and limiting
file writes to disposable storage and standard devices.

`floor` changes only the entrypoint. It measures the signed integer printed
for each input against Python's `math.isqrt`. A well-formed incorrect integer
from Kōdo is recorded as a mismatch. A tool failure or incorrect SEMAPRAX
result fails this experiment. This probe is separate from task conformance.

`latency` selects the first upstream scalar example per task, prints one
integer, and alternates which compiler goes first by task. Each language
uses its own submitted algorithm and default native backend. Build time
includes process launch, compilation and linking once per task. The first
validated execution warms the executable. Seven later wall-clock samples
include spawning, loading, computation, printing and waiting. All must
match. Process startup and linking dominate these tiny tasks. Do not
interpret this as isolated algorithm throughput or a release-build ranking.
