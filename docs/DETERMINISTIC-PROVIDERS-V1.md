# Deterministic provider requirements

A command can restrict the provider serving a capability for the whole
invocation. Put the marker beside the capability in the module's `permit`
and in the `uses` of any helper whose caller must carry the requirement.
A marker alone grants nothing.

| Marker | Required in the same row | Supported selection |
| --- | --- | --- |
| `clock.pinned` | `clock.read` | Plain interpreter run with `--fixed-clock-ms N` |
| `fs.isolated` | `fs.read` or `fs.write` | Hosted filesystem command with an in-memory fixture |
| `network.http.recorded` | `network.http` | Hosted network fixture, or a single-file GET with both host grant and HTTPS fixture on the interpreter or Unix native runner |

```semaprax
module demo.clock;
permit { clock.pinned, clock.read, process.stdout.write }

@id("demo.tick")
fn tick() -> i64
    uses { clock.pinned, clock.read }
{
    clock_read()
}

@id("demo.main")
fn main() -> i64
    uses { clock.pinned, clock.read, process.stdout.write }
{
    println(string_from_i64(tick()));
    0
}
```

Run the example with `semaprax run clock.spx --fixed-clock-ms 1700000000123`.
The supplied time is a canonical decimal integer between 0 and
253402300799999 inclusive. Every helper sees the same value, including
an imported helper that only declares `clock.read`. Without a fixed value
the marked program is refused before its first output. A clock value
supplied through a Rust interface that cannot distinguish a wall-clock
sample from a pinned value cannot satisfy this restriction.

## Propagation and limits

The graph's `permits` and function `effects` keep the requirements.
Callback effects and callees propagate through ordinary effect rows.
Nested constraints accumulate. An explicit caller row cannot silently
drop a marker. A dependency's module restriction on a reached capability
must also be permitted by the application. An unpaired marker or an
incompatible CLI selection gives `SPX-E164`. Ordinary effect and import
diagnostics still apply. The private execution copy used by a supported
CLI adapter discharges a requirement only after the selection is checked.

Existing grants, budgets, operation restrictions, URL checks and failure
selection still apply. The CLI has no isolated filesystem provider.
Use `hosted_interpreter::execute_filesystem_command` with
`FixtureFileProvider`. A directory handle, even a read-only one, does
not satisfy the requirement. Hosted embedders are trusted to implement
the provider traits faithfully. Unknown providers default to refusal.

For a marked [single-file GET](HTTPS-CLIENT-IO-V1.md#single-file-get),
give both `--allow-https example.test` and `--https-fixture reply.json`.
A missing, mismatched or exhausted fixture cannot select live transport.
A recording supplies responses, never authority, issuer authenticity,
freshness or evidence that the remote service still behaves that way.
Interpreter command output with `--json` and an explicitly selected
fixed time or HTTPS fixture uses `semaprax.single-file-command.v2`
with `provider_mode` equal to `pinned_clock` or `recorded_https`.
That field contains no paths, URLs, credentials, responses or timestamps.
Program output may contain values the program deliberately writes.

The dedicated command-policy adapter, ordinary standalone builds and
Web targets do not certify marker-bearing programs. A policy's existing
fixed-time setting remains available to unmarked programs. There is no
implicit provider for a combination that a selected adapter cannot meet.

## Focused check

```sh
cargo test --locked --offline -p semaprax --test language --test project --test interpreter_v1 --no-fail-fast -- provider_mode imported_pinned_clock recorded_https_requires single_file_https_get_requires --test-threads=1
```
