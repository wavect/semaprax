# Bounded Process I/O v1

Status: implemented bounded process profile; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md).
Broader physical-provider platform support and the full process/library goal
remain separately scoped.

Audience: compiler contributors, standard-library authors, host-adapter
implementers, and reviewers of capability boundaries.

Bounded Process I/O v1 defines one explicit process request and one complete
result. It does not grant checked code ambient process authority, shell access,
or arbitrary executable lookup.

## Request

The source-level operation has this exact eight-argument signature:

```semaprax
process_run(tool: usize, argv: borrow Slice<u8>, argv_length: usize,
            stdin: borrow Slice<u8>, stdin_length: usize, timeout_ms: usize,
            stdout_max: usize, stderr_max: usize) -> own Bytes
```

Its stable operation identity is `core.host.process-run`. An explicit numeric registry tool identity selects the executable, never a
path, `PATH` lookup, shell command, or shell script. The registry entry supplies
the executable, explicit working directory, environment policy and argv policy.

The argv wire starts with one little-endian `u32` argument count. Each item
then contains a little-endian `u32` byte length and that many non-NUL bytes.
Empty arguments and non-UTF-8 bytes are admitted. `argv_length` selects the
exact wire prefix; `stdin_length` selects the stdin prefix. Trailing staging
bytes outside these prefixes are ignored, but trailing bytes inside the argv
wire are rejected. The request carries the
combined argv wire and stdin input within 65,536 bytes, a timeout between 1
and 30,000 milliseconds, and the existing maximum of 16 arguments.

An invocation admits at most 16 process runs and 1 MiB of cumulative input
plus reserved output-wire bytes. The complete request must pass validation
before capacity is reserved. That reservation is consumed even if launch, I/O
or settlement fails; it is never refunded. Arithmetic and wire lengths are
checked before launch.

## Checked timeout recovery

The opt-in `process_run_checked` operation (`core.host.process-run-checked`)
has the same arguments, owned result type, `process.execute` capability and
reservation rules as `process_run`. The latter still stops on timeout.
A checked graph call records
`timeout = "empty-owned-bytes-only-after-confirmed-settlement"`.

When the provider reports timeout (4), the checked call requires an immediate,
successful settlement (0) before resuming the caller. It discards any partial
output and returns an owned byte sequence of length zero. A completed process
always returns at least 32 bytes, even with empty streams. A failed settlement
preserves the original timeout failure and prevents another launch. Final
invocation settlement still runs before publication. No path refunds a
reservation or retries a tool automatically.

The provider must be able to confirm cleanup at that boundary. Authority
denial, cancellation, lost ownership, invalid output and other errors remain
terminal. The interpreter's cancellation error adds no callback status to
the v1 wire. The host remains responsible for truthful settlement.

`std.process.run_checked` returns an `Output`. Borrow it with `classify` to
distinguish `Expired`, `Success`, `Nonzero { code }`, `Signalled { number }` and `Invalid`.
The two payloads copy the exit code or signal number. The caller retains
the original output for stream access.
Only completed outputs pass `valid` and have a termination code. An authored
empty buffer also classifies as `Expired`, so the tag alone cannot attest to
provider cleanup. See [optional tool](../examples/optional-tool/README.md)
for the local example and the scope of its focused checks. This addition
postdates the hosted release baseline above.

## Result wire

A completed process returns exactly one version-1 little-endian wire:

1. `u64` version `1`;
2. `u64` termination, encoded as `(code << 2) | kind`, where kind `0` is a
   normal exit with a `u32` exit code and kind `1` is a nonzero `u8` signal;
3. `u64` stdout length;
4. `u64` stderr length;
5. the exact stdout bytes; and
6. the exact stderr bytes.

The reservation satisfies `32 + stdout_max + stderr_max <= 65,536`. Each
returned stream must fit its requested maximum, and the complete wire must
have exactly `32 + stdout_length + stderr_length` bytes, without trailing data.
The caller receives a result only after both pipes and the child settle.
Settlement returns success `0` or failure status `7` before publication; failure
publishes no partial output. A normal exit with a nonzero code is still a
settled result, not by itself a process-I/O failure.

## Closed failures and authority

Failures use `semaprax.process.v1`:

| Code | Meaning |
| --- | --- |
| 1 | invalid request input or wire |
| 2 | process authority denied |
| 3 | process launch failed |
| 4 | timeout |
| 5 | capacity exceeded |
| 6 | pipe or process I/O failure |
| 7 | child or pipe settlement failed |

The provider is explicit and trusted for its registered tools. It enforces the
registry's cwd, environment, and argv policy and grants no arbitrary path,
shell, network, filesystem, or ambient environment authority. The contract
does not claim a hard OS-level reap deadline, sandbox confinement, or hosted
production support.

The registered physical provider is owned by
`src/process_provider/registered.rs` and
`src/process_provider/registered/platform.rs`. Registration holds an already
opened executable and cwd, an explicit `argv0`, a canonical private
environment, and a numeric tool policy; it never resolves paths, consults
`PATH`, inherits the host environment, or discovers the current directory.
The platform adapter uses Linux `fexecve` and Darwin suspended-launch
attestation of the held cwd vnode and executable mapping. It creates separate
stdin, stdout, and stderr pipes, applies the request deadline, kills the
process group on timeout or failure, and reaps the child before publication.
Failed settlement is quarantined and blocks subsequent launches until the
leader is reaped and its process group disappears. Quarantined reaped
identities are never signalled again. The embedding must preserve exclusive
reaping of this provider’s children. An ignored, custom, or `SA_NOCLDWAIT`
SIGCHLD policy is rejected before launch; detected loss of child ownership
permanently quarantines the identity without further signals. An uncertain
raw descriptor close fails by terminating the host, rather than silently
relinquishing descriptor authority. This low-level provider is a separate implementation
from Git process authority and reuses none of that authority.

## Project and graph admission

`ProcessV1` is the additive Graph v44 / Project v18
`process-io.v1` profile. It permits `process.execute` together with the
existing `process.environment.read`, `process.args.read`,
`process.stdin.read`, `process.stdout.write`, and `process.stderr.write`
capabilities: six permits in total. It rejects filesystem and network effects,
legacy single writes, and every older profile. Existing manifest, graph,
descriptor, carrier, and target bytes remain frozen.

The profile's graph facts identify the numeric registry tool, request bounds,
timeout, cumulative reservation, complete-result settlement, termination
encoding, output-wire limits, and the closed failure domain. The package gate
covers the interpreter, native C11 `-O0`/`-O2`, and Core Wasm example,
conformance, and bundled-consumer commands. The historical local witness also
included five physical Darwin provider cases; those observations retain their
original host and execution scope.

The implemented release corpus is hosted green. Additional physical-host
support and broader process functionality require their own declared scope and
provisioned evidence; neither a mock provider nor backend execution proves an
unselected physical-provider scenario. General public process support,
production confinement and full standard-library completion are not implied.
