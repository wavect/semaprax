# Terminal Sessions v1

Status: host-side facility with locally run focused tests.

Audience: host integrators and compiler contributors.

Six Rust host checks passed locally on macOS, including interaction with a
real pseudo-terminal. There is no SEMAPRAX source operation, CLI option, native
ABI or Wasm import for it.

`process_provider::terminal::run` starts one program on a new pseudo-terminal
and carries out a fixed script. It lets a host test terminal detection, resize
handling and interactive input, which the pipes of
[Bounded Process I/O v1](BOUNDED-PROCESS-IO-V1.md) cannot exercise.
[Terminal Events v1](TERMINAL-EVENTS-V1.md) decodes terminal input and is
independent of this adapter.

## Authority

A `TerminalGrant` names a tool identity, an absolute program path, an absolute
working directory, the complete child environment and an argument policy. `run`
without a grant returns `AuthorityDenied`, as does another tool identity or a
refused argument list. No existing process provider, command policy or
capability implies a grant. `PATH` is not consulted and no host variable is
inherited.

## Session

A `TerminalRequest` holds an ordinary `ProcessRequest`, the initial size and
the steps. `stdout_max` bounds the output. The stdin must be empty and
`stderr_max` must be zero, because a terminal has a single output.

| Step | Effect |
| --- | --- |
| `Send` | writes bytes through the terminal's line discipline |
| `Await` | waits for bytes in the output after the previous match |
| `Resize` | sets the size, then sends `SIGWINCH` to the process group |
| `Disconnect` | stops the program; valid only as the last step |

Steps run in order. Signals can coalesce, so a script that must observe every
resize awaits the program's response before the next one. After the last step
the session waits for the program to exit.

The deadline starts before terminal setup and covers all steps. An explicit
`AgentCancellation` is checked immediately before launch and during the
session. The synchronous operating-system spawn itself cannot be interrupted
by this adapter, so its completion may exceed the deadline. Every end of a session,
including a normal exit, kills the remaining process group. It then waits at
most one second for the group to disappear. If that is not confirmed, the
result is `SettlementFailed`, whatever else happened. An unconfirmed
settlement prevents further terminal launches in this process. Other sessions
already in flight are not stopped by that latch. Failures publish no output.

`modes_restored` compares the input, output, control and local mode flags with
those before the launch. It does not compare control characters such as `VMIN`.
The adapter never changes the modes of the host's own terminal.

## Bounds

| Resource | Limit |
| --- | --- |
| Deadline | 1 to 30,000 ms |
| Arguments | 16 |
| Argument wire, `Send` and `Await` bytes together | 65,536 |
| Output | `stdout_max`, at most 65,504 bytes |
| Steps | 256 |

`ProcessInvocationBudget` does not count step bytes. It applies to language
invocations, which cannot reach this adapter.

## Platforms

| Target | Support |
| --- | --- |
| macOS | locally exercised on Apple silicon |
| Linux, other Unix, Windows, Wasm | `TerminalGrant::new` returns `Unsupported`; nothing is launched |

## Limits

- The program is not a session leader, and the new terminal is not its
  controlling terminal. Safe Rust cannot call `setsid` between fork and exec.
  Ctrl-C therefore sends no signal, job control is absent and a disconnect
  sends no `SIGHUP`.
- For the same reason, the program's `/dev/tty` is the controlling terminal of
  the host, if the host has one. Registered process tools share this exposure.
  Run untrusted programs from a host without a controlling terminal.
- The grant holds a path, not an open file. A program replaced at that path
  runs. Registered process tools attest the executable; this adapter does not.
- A descendant that leaves the process group is neither seen nor stopped.
- The host must not independently reap adapter-owned children or configure
  automatic reaping of `SIGCHLD`. The group identity is protected by keeping
  its child leader unreaped until after the group signal. A competing reaper
  can invalidate that protection between observation and signalling.
- The child inherits host descriptors that lack close-on-exec.
- The script is fixed before the launch, so a host cannot choose a step from
  earlier output.
- In canonical mode, macOS limits the length of one input line.

## Regression

```sh
cargo test --locked -p semaprax --test useful_data terminal_sessions:: -- --test-threads=1
```
