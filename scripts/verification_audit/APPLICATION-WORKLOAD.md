# Check an application on the current compiler

Run a single trusted, offline project in a private copy. The default example
uses the first-party collection pipeline. The workload must already be
canonical and return one known i64 from main without external effects.

```sh
python3 -IB scripts/verification_audit/application_workload.py \
  --compiler "$SPX" --revision "$FULL_SHA" --scratch "$EMPTY_SSD_DIR" \
  --node "$NODE" --execute
```

For another project pass `--workload /absolute/path/to/workload.json`.
Place the manifest beside `semaprax.toml`. Supply a short identifier in
`name`, the integer oracle in `expected`, and an object in `files` mapping
each relative input path to `sha256:` plus its 64 lowercase digest digits.
Include `semaprax.toml`, all sources and any required lock and dependency
files. The limit is 256 regular files and 16 MiB total. Never include secrets.
Inputs must have no symlinks. Change the expected result and pins together
with intentional application changes. Keep scratch outside the checkout.

The explicit flag authorizes local compiler and generated-program execution.
Run only trusted tools and projects. The checker grants no SEMAPRAX host
effects and does not sandbox external executables. It checks pinned bytes
before copying and after execution. Tool digests identify the binaries used.
The supplied revision is a caller assertion. The default library digest
identifies the checkout source and cannot attest what the compiler embeds.

The report lists each command's elapsed time and the OS high-water mark
across completed child processes so far. The memory figure cannot isolate
one command or sum a process tree. Timeouts kill the command process group.
Outputs are capped at one MiB per stream. The interpreter, native and Node
Wasm results must match the same oracle. Omitting Node leaves Wasm
unmeasured. Unsupported workload shapes may fail compilation.

An invalid source and stale semantic edit exercise rejection on small
separate fixtures. Synthetic control processes demonstrate a wrong value,
crash and timeout. The deliberate unavailable target stays unmeasured.
Controls do not indicate actual compiler bugs. A failed measurement exits
one. Invalid inputs and harness errors exit two. No cross-release check runs.

## Local bundled pipeline observation

On macOS arm64, the implementation in `753fcd57a5fcc61972dee104236b566eb0f3a84f`
returned 262668 on each target. The local debug compiler was built before
the final documentation, harness and source binding refresh. Its SHA-256
was `7614f7db6eec79341088dc41299a55d0eba032916b638431a474246e7b9d3a0b`.
This first-party sample leaves the independent application corpus in #3985
unmeasured.

| Command | Elapsed ms | Cumulative child peak KiB |
| --- | ---: | ---: |
| Interpreter | 108.06 | 67952 |
| Native | 840.86 | 68304 |
| Wasm build | 141.99 | 68752 |
| Node execution | 67.88 | 68752 |

Canonical formatting converged. The invalid program produced SPX-T103
and the stale edit produced SPX-G409. The harness distinguished the
wrong value, signal exit, timeout and unmeasured target in one run.
These single observations include process startup.

## First-party input for downstream accounting

The [local run record](pipeline-macos.json) uses the bundled pipeline at
`2727c64424452bb59cd35c727fd966d653e2634b`. The development compiler
`c8b56e201844` was built before the final source custody refresh. On macOS
arm64 the interpreter, native executable and Node WebAssembly all returned
262668. The interpreter took 118.68 ms, the native build and run 727.64 ms,
the Wasm build 139.47 ms and Node execution 69.47 ms. These are single
observations with process startup. All twelve measured cases passed and
the unavailable control remained unmeasured.

This project contributes two first-party source files and **zero independent
consumers**. The revision is a local assertion. Use the exact source,
compiler, library and Node digests in the record to identify this run.
