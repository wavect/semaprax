# Check an installed CLI before using diagnostic modes

Use this host tool to confirm that a trusted, explicitly selected executable
reports the expected version, advertises the required commands, and actually
answers a small set of probes. It does not install a tool or run a source
program. Use absolute paths on a POSIX host with Python 3.11 or newer. Keep
the compiler and the saved evidence in trusted, stable locations. Supply
an existing private directory for temporary output.

```sh
tool=scripts/surface_audit/cli_compat.py
set -- --compiler "$SPX" --scratch "$SSD_TMP" --expect-version 0.11.0
python3 -I -B "$tool" "$@" --full > "$SSD_TMP/compat.json"
python3 -I -B "$tool" "$@" --verify "$SSD_TMP/compat.json" --max-bytes 1024
```

If you already have an independently trusted binary digest, append
`--expect-sha256 "$EXPECTED"` with the `sha256:` prefix and 64 lowercase
hexadecimal digits. This check occurs before launching the executable.
Version checking alone requires executing it. No digest in a submitted
receipt selects a compiler, path or command.

## What runs

The [driver](cli_compat.py) starts each process serially in a fresh private
working area for the probe run. It supplies explicit standard input and only
`HOME`, `TMPDIR` and `LC_ALL` in the environment. The per-process timeout
is 30 seconds. Each output stream is limited to 64 KiB with one extra byte
to detect overflow. These controls do not sandbox a hostile binary.

| Probe | Required behavior |
| --- | --- |
| `--version` and `version --json` | Numeric version matches the expectation. Both agree on the build commit or both report it unknown. The exact v1 machine envelope has beta maturity and Rust minimum 1.88. |
| `help check` | Each required usage appears exactly once, including triage within the session choices. Extra well-formed usages remain visible in the output digest. |
| Batch and verdict | Two identical parse errors followed by a valid source retain their order. The batch binds each source and the pinned successful revision. The verdict binds the entire request. |
| Brief | Raw valid and invalid sources return the expected exit and array, including diagnostic code, span and message on rejection. |
| Triage | A mixed batch groups the adjacent errors. A clean batch produces one accepted run. |
| Session triage | A mixed frame with leading whitespace then a clean frame produce the exact two replies, each bound to its own bytes. Exit 1 preserves the earlier failure. |
| Malformed triage request | An empty array yields exit 2, no stdout and the expected refusal and usage hint. |

The expected [wire shapes](../../docs/DIAGNOSTIC-WRITER-V1.md) are fixed
for this probe set. An intentional change to a rendered revision, version
schema or diagnostic text requires reviewing the expectations. A pass says
nothing about untested commands, actual target availability, publisher
identity, install provenance or production readiness.

## Results and replay

A successful run emits a single LF-terminated JSON object. The default
`semaprax.cli-compat-summary.v1` contains the version, compiler hash, probe
count, observation digest and digest of the complete receipt. The
`--full` form emits `semaprax.cli-compat.v1`, including the driver hash,
build commit and all eleven ordered observations. Each records the command
arguments, status, stdout size and SHA-256 digests of stdin, stdout and
stderr. The observation digest covers the compact JSON array plus LF.
Both forms declare no authority.

`--verify` reads a full receipt as opaque bytes, repeats the probes and
requires exact equality with the new result. The driver rechecks its own
bytes, the binary and the supplied receipt. A temporary change restored
between observations can escape detection. `--max-bytes` limits the final
output including LF, up to 256 KiB. No partial report is published on a
probe or budget failure. Operational refusals exit 1 with a stable reason
such as `version_drift`, `help_drift`, `triage_wire`, `refusal_status`,
`receipt_drift` or `output_limit`. Usage errors exit 2.

Run the focused checks separately. The live replay requires both environment
variables. Without them the remaining cases still check altered observations,
wrong identity, output limits, stale receipts and malformed executables.

```sh
SPX="$SPX" SEMAPRAX_AUDIT_SCRATCH="$SSD_TMP" python3 -I -B -m unittest discover \
  -s scripts/surface_audit -p test_cli_compat.py -v
```
