# Hosted command operation budgets v1

Status: API reference.

Audience: developers embedding SEMAPRAX commands.

The hosted interpreter accepts per-invocation and per-call operation limits.
The [compiled entry points](#compiled-invocation-limits) accept invocation
limits for native and Core Wasm line commands. All three are opt-in Rust
APIs. Default CLI and Project wrappers retain their existing behavior.
A budget grants no capability. Command inputs and output transcripts remain
explicit, and the existing profile, admission, fuel, capacity, ownership,
failure and settlement rules remain in force.

Call `hosted_interpreter::execute_language_command_budgeted` with the checked
`ResolvedProgram`, selected stable entry ID, `HostedCommandInput`, fuel and a
`HostedCommandBudget`. The existing unbudgeted API retains its old behavior.
The budget has one invocation-wide `CommandEffectLimits` and an optional map
from admitted persistent function IDs to per-call limits. Limits independently
cover `arguments_read`, `stdin_read`, `stdout_write` and `stderr_write`.
Every limit has a minimum (default zero) and optional maximum (`None` means
unlimited, `Some(0)` denies the first operation). Minimum greater than maximum,
unknown/non-admitted function IDs, more than 256 function limits or an event
limit above 256 are refused before execution.

Each relevant semantic operation is charged once. `args_len` and `arg_utf8`
charge argument reads. `stdin_read` charges stdin reads. `stdout_write` and
`stdout_append` charge stdout writes. `stderr_write` and `stderr_append` charge
stderr writes. Empty writes still count. Arguments are evaluated and checked
first. The limit is checked before consuming input or staging output. A
permitted operation is charged even if its own later check fails. The meter
counts semantic operation entries. Byte volumes, syscalls, physical I/O, CPU and
allocations fall outside this meter. Existing transcript byte bounds and interpreter fuel are separate.

An invocation frame starts with zero counts. Each call to a configured function
pushes a fresh nested frame and pops it on all normal or failed returns. Each
operation is checked against every active frame, innermost first, before any
counter changes. A denial increments none. Successful charges increment all
active frames, so unannotated callees count against their ancestors and
repeated calls receive fresh configured function frames. Argument evaluation
belongs to the caller, before the callee frame. The function frame covers its
preconditions, body, postconditions and settlement. Minima are checked in
stable effect order only after normal return from their own frame. An earlier
language, fuel, depth or guard failure is never replaced by a minimum failure.
The invocation minimum is checked after the selected command returns, before
publication. Both `true` and `false` are normal command returns.

Maximum denial, minimum failure and counter overflow yield a structured
`BudgetFailure` identifying the effect, scope, limit and already charged
count. The enclosing existing command outcome is a guard failure, and both
staged output transcripts are cleared. Normal completion preserves the
existing success-only publication behavior. Each separate API invocation
starts with fresh counters. Policy does not grant filesystem, network or
process authority.

`HostedBudgetedCommandResult` identifies the entry and whether the command
returned, carries the ordinary settled command result, and attaches a typed
`HostedBudgetObservation` to this caller-held invocation. The observation
contains the selected policy, invocation counts (the `used` array in argument, stdin, stdout, stderr order), failure and a bounded prefix
of redacted operation-charge events. Each event contains only its effect,
invocation-wide charged count and denial bit. It contains no input arguments,
input or output bytes. `max_events` defaults to zero. `dropped_events` and
`events_truncated` explicitly indicate omissions. Neither truncated events nor
the observation are a proof, authority, durable receipt, source digest or
cross-process replay claim. The caller retains the checked program and result.

Focused verification belongs to the existing useful-data harness.

```sh
cargo test --locked --test useful_data hosted_budget_
```

Run only focused checks in a private SSD target directory. The tests cover
allowed/denied boundaries, each counter and minimum, nested frame isolation and
bubbling, failure precedence, cleared transcripts, explicit truncation and
redaction, invalid configuration, and legacy behavior. These are local
interpreter observations. They do not establish native or Wasm parity.

## Hosted transcript publication policy

The opt-in `execute_language_command_with_publication_policy` accepts the
ordinary hosted budget and an explicit `HostedPublicationPolicy`. Each output
channel can be denied independently. Optional per-channel and combined byte
ceilings bound the staged transcripts eligible for release. Empty denied
channels are allowed. Equality with a ceiling succeeds. Both `true` and `false`
are normal returns. A denial clears both transcripts, marks the command
incomplete, and returns a content-free `HostedPublicationFailure`. Checks
are ordered stdout denial, stderr denial, stdout limit and stderr limit.
The checked sum must then fit the combined ceiling. An earlier command or budget failure takes
precedence. The policy runs after evaluation and budget minima, so it does not
limit staging memory or execution work. It classifies channels. It cannot
identify secrets or track information flow. Default CLI behavior stays
unchanged. The focused `hosted_publication_policy_` regression covers both
Boolean outcomes, an empty argument and the UTF-8 length of a four-byte scalar.

## Bounded hosted command batch

The opt-in Rust `execute_language_command_batch` receives one checked program,
one explicit stable command ID, a nonempty ordered slice of at most 64
`HostedCommandInput` values, per-item effect limits and publication policy,
and `HostedBatchLimits`. It validates the program, command and every input
before executing any item. Each item retains the ordinary argv-plus-stdin
limit; the combined inputs may occupy at most 1 MiB. The checked admission is
borrowed only for this batch. Each item receives fresh argument, stdin,
transcript and operation-meter state; failure of one item does not affect the
next. Inputs remain caller-supplied and add no ambient authority.

The caller supplies per-item fuel, aggregate semantic steps and aggregate
released transcript bytes. Total fuel is at most 64 times the ordinary
per-invocation ceiling; total released bytes are at most 64 times 65,536.
Before each item, its fuel is the smaller of its per-item limit and remaining
total. When no total fuel remains, that and all later items are `NotRun`.
An item which exceeds the aggregate output limit returns `OutputLimit`, with
both its transcripts cleared; later items are `NotRun`. Equality is admitted.
An earlier ordinary or per-item publication failure retains its own outcome.
The result records ordered item outcomes, used steps and released bytes.
Neither a per-item nor an aggregate limit measures admission, input copying,
memory, physical time or physical I/O. This is an interpreter-only API, not
compiled backend batch support. The three `hosted_batch_` regressions cover
admission, fresh state, publication failures and exact aggregate boundaries.

## Compiled invocation limits

Two opt-in Rust library routes now compile the four `CommandEffectLimits`
into a selected Line Command I/O v1 artifact. Pass a checked resolved
program, the explicit command ID, and a reference to the limits.

| API | Observable refusal |
| --- | --- |
| `codegen::emit_hir_c_with_line_command_budget` | The semantic runner records `semaprax.command-budget.v1` with an adapter status. The process adapter returns 2 with its ordinary fixed error message. |
| `wasm::emit_line_command_budget` | The raw wrapper sets the ordinary data status to −1 and exports `__spx_command_budget_status_v1`. The host checks status before using results. |

Both retain the existing permit, type, cleanup and command admission
checks. A minimum above its maximum fails emission. The C runner owns its
counters in command state. The Wasm wrapper resets four private i64 globals
and the exported diagnostic marker on every entry. The module requires the
existing trusted non-reentrant host. All guards execute after argument
evaluation and before the operation. Zero-length writes count. A failed
command never publishes its staged transcripts. Only a successful command
can trigger the minimum checks. Diagnostics use the following stable codes.

| Operation | Maximum reached before another operation | Minimum missed on return |
| --- | ---: | ---: |
| Argument access | 1 | 5 |
| Stdin read | 2 | 6 |
| Stdout write or append | 3 | 7 |
| Stderr write or append | 4 | 8 |

These are compiled invocation limits. Per-function policies and the event
prefix belong to `HostedCommandBudget` and are unavailable on the compiled
routes. The API accepts only the invocation limit type, so it cannot silently
ignore a nested policy. Host-side argument construction, OS-level input
snapshotting, allocation costs and physical writes are outside the counts.
Neither existing CLI builds nor default Project wrappers opt into this ABI.

The focused `line_command_io_native::` test group compares two input lengths,
one of which skips a second append. Nine policies exercise all channels,
minimum-only, combined, denied, unsigned endpoint and fresh invocation
behavior. The native test checks staged output against the hosted API at
`-O0` and `-O2`. Node invokes each Wasm instance four times and checks
provider counts, result, failure markers, release of owned input and cleared
memory on failure. Both Clang and Node are needed to reproduce these runs.

## Compiled publication policy

Pass an additional `&HostedPublicationPolicy` after `&CommandEffectLimits` to
`codegen::emit_hir_c_with_line_command_policy` or
`wasm::emit_line_command_policy`. Both encode the explicit policy into the
artifact. The existing `_budget` routes continue to select operation limits
alone. The new routes validate the same entry and limits and retain the same
failure channel, including diagnostic codes 1–8 above.

Publication runs after ordinary success and the minimum checks. The first
applicable rule wins. Any denial withholds **both** channels. The host can
distinguish the following reasons.

| Code | Hosted failure | When it applies |
| ---: | --- | --- |
| 9 | `StdoutDenied` | Nonempty stdout on a denied channel |
| 10 | `StderrDenied` | Nonempty stderr on a denied channel |
| 11 | `StdoutLimit` | Stdout bytes exceed the selected maximum |
| 12 | `StderrLimit` | Stderr bytes exceed the selected maximum |
| 13 | `TotalLimit` | Combined bytes exceed the selected maximum |

The existing staging bounds keep the combined size representable. C guards
the subtraction for the remaining capacity. Core Wasm widens both lengths
before adding them and compares unsigned values. The native semantic result
retains the domain and code. Its process adapter exposes only the generic
failure message and exit 2. A Wasm denial sets the marker and discards the
staged byte regions. Read status before consuming either length. The
non-reentrant host is trusted throughout the invocation. A host that reads
its own linear memory during execution could see intermediate data.

The `line_command_io_native::` integration tests exercise 12 publication
policies on two inputs, including earlier operation failures and maximum
unsigned ceilings. They check the ordinary Clang adapter at `-O0` and `-O2`,
inspect the semantic status through its runner hook, and invoke each Node
instance four times. No extra capability is granted by a successful release.
