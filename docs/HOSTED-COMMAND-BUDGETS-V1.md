# Hosted command operation budgets v1

This opt-in Rust API adds invocation-owned operation limits to the existing
checked `execute_language_command` reference-interpreter route. It does not
change SEMAPRAX syntax, compiler contracts, language semantics, generated code,
native or Wasm backends, the CLI, or the effect-free `semaprax.interpret.v1`
wire format. It grants no capability. Command inputs and output transcripts
remain explicitly supplied and the existing profile, admission, fuel, capacity,
ownership, failure and settlement rules remain in force.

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
