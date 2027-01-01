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
