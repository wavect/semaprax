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

## Reconcile all twenty tasks

`audit_pairs.py` checks the three committed sets of raw results against
the pinned upstream task and solution objects, local source bytes and
independent arithmetic and list oracles. Pass `--verify` to compare the
fresh summary with a trusted copy, including all receipt hashes. This
checks consistency. A new measurement needs its own review of the tools
and sources that produced it.

```sh
python3 -I -B audit_pairs.py --kodo "$KODO" --verify local-audit.json
python3 -I -B native_prompts.py --kodo "$KODO" --compiler "$SPX"
KODO="$KODO" python3 -I -B -m unittest discover -s . -p 'test_audit_pairs.py'
```

`native_prompts.py` verifies the retained audit before using the repository
fixtures. The executable compiler comes from the explicit absolute argument.
It builds a fresh executable per observation. For the two sequence tasks
this means one invocation for the length and one per element. All 54 observed
integers must match the prompt vectors and the upstream native stdout in
order. Three sequence lengths must also match. These 57 builds are an
output comparison only. The separate latency experiment equalizes the
number of programs and prints on the first ten scalar inputs.

## Shared collection inputs

Use a disposable checkout, the toolchain isolation above and absolute paths.
Both commands here require the explicit Z3 library. Run them sequentially.
The second command also needs the pinned tiktoken installation and cache.
Generate the first receipt locally when the tool digests differ. Save the
new result only after the first command succeeds.

```sh
python3 -I -B collection_pairs.py --compiler "$SPX" --kodo "$KODO" \
  --kodoc "$KODOC" --runtime "$KODO_RUNTIME" --z3-library "$Z3_DYLIB" \
  > pairs.tmp && mv pairs.tmp local-collection-pairs.json
python3 -I -B matched_drivers.py --compiler "$SPX" --kodo "$KODO" \
  --kodoc "$KODOC" --runtime "$KODO_RUNTIME" --z3-library "$Z3_DYLIB"
python3 -I -B -m unittest discover -s . -p test_collection_pairs.py
```

[Paired execution](local-collection-pairs.json) replaces only the pinned
Kōdo entrypoint, preserving all algorithms and contracts. Each Kōdo program
prints results in case order, including sequence length before elements.
SEMAPRAX builds one program per observed integer. The oracle checks all
outputs. Binary search can select another occurrence of a duplicate only
when the returned index actually names the target. SEMAPRAX must still
return the first occurrence. Build failures, execution failures, unexpected
output and incorrect results stop the comparison.

[Matched source cost](local-matched.json) counts a separate program per
input using the same single observation on each side. The SEMAPRAX source,
successful status and stdout for this observation must match the preceding
receipt. The Kōdo side executes fresh single-input programs. Sequence length
is the only measured observation for sort and merge. The previous replay
checks all elements. The digest links help detect accidental drift. Use
trusted tools and generate both receipts locally for independent evidence.
