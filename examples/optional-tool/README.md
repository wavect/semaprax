# Continue after an optional tool times out

The command in [app.spx](src/app.spx) runs registered tool 7 with no arguments
or input and a 100 ms deadline. Only a confirmed timeout lets the command
start tool 8. It succeeds if that tool exits with code 7 and writes `A` to
stdout and `!` to stderr. The command stages four zero bytes on each of its
own output streams so the test can check publication on success and rollback
on failure.

```sh
semaprax check examples/optional-tool
semaprax fmt --check examples/optional-tool
```

Checking requires no executable registry. To execute the command, an embedder
must supply a process provider with these two entries. There is no shell or
path lookup. See the [registered provider test](../../tests/useful_data/process_timeout_physical.rs)
for a host that holds the executable and working directory open. The first
tool forks a descendant that keeps the pipes open. The second verifies that
the descendant has disappeared before writing anything. This test extends
both deadlines to 1.5 seconds to allow for startup.

## Use the library

With `std.process`, call `run_checked` and match `classify(output)`. Pattern
matching binds the exit code or signal number directly. The original output
is still available for reading the streams. See the
[package consumer](../../std/process/src/tests.spx) for the imports and cases.

| Case | What the caller can use |
| --- | --- |
| `Expired` | No streams or termination code. Decide whether to continue. |
| `Success` | Complete streams and exit code zero. |
| `Nonzero { code }` | Complete streams and the nonzero exit code. |
| `Signalled { number }` | Complete streams and a signal number. |
| `Invalid` | Reject the malformed nonempty value. |

The example decodes the primitive directly to show the wire boundary.
Only interpret an empty result as confirmed expiry when it comes from
`process_run_checked`. Anyone can construct empty bytes. Failed cleanup
stops execution and the original reservation remains spent. See the
[process contract](../../docs/BOUNDED-PROCESS-IO-V1.md#checked-timeout-recovery).

## Reproduce the focused checks

From the repository root with Clang and Node available, run

```sh
SPX_REQUIRE_CLANG=1 SPX_REQUIRE_NODE=1 cargo test --locked -j 1 -p semaprax --features unstable-native-host-internal,unstable-workflow-profiling --test useful_data --test project -- process_io:: standard_library::process:: --test-threads=1
```

The native C and Core Wasm tests use scripted callbacks. The registered
provider test runs real processes through the interpreter. Local evidence
for that case covers macOS. Linux and hosted execution remain unverified.
