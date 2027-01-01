# Terminal Events v1

Status: host-side facility with locally run focused tests.

Audience: host integrators and compiler contributors.

A host can give a checked program a [finished transcript](#give-the-events-to-a-checked-program)
on standard input or start a [running session](#run-an-application-between-events)
that waits for each event, keeps its state and redraws.
The focused `useful_data` tests passed locally on macOS, including a real
pseudo-terminal, scripted replay, short waits, cancellation, input refusal
and restoration after a blocked output timeout.

There is no SEMAPRAX terminal operation, native ABI, Wasm import, CLI option
or implicit terminal grant. The host owns the terminal and its modes. The
program never receives a handle.

## Decode events in the host

`hosted_interpreter::terminal_events::Decoder` accepts bytes explicitly supplied
by its caller. It emits ordered UTF-8 character and Ctrl-letter keys, arrows, Enter, Backspace,
Escape, bracketed UTF-8 paste, bounded CSI and 7-bit OSC, DCS and APC replies, caller-injected resize and
end events. The caller chooses when an isolated Escape has timed out via
`flush_escape`; other incomplete UTF-8 and control sequences are refused at
end of input. The decoder never writes to the terminal or evaluates replies.
Unknown complete CSI sequences are replies; malformed sequences are refused.
OSC ends with BEL or `ESC \`; DCS and APC end with `ESC \`. The complete
control string, including framing, is the reply. Payloads must be valid UTF-8;
embedded C0 controls, DEL and an Escape not followed by `\` are refused.
The terminator and framing count toward the 4,096-byte reply limit. A control
string inside a bracketed paste remains paste data.

Each decoder admits at most 65,536 input bytes, 8,192 pending bytes, 4,096 bytes
per paste or reply, and 4,096 events including end. An invalid sequence or
capacity refusal is sticky and clears pending events. Events taken with
`next_event` cannot be recalled; `into_transcript` and `run_program` publish
only a whole sequence. Resizes are explicitly injected by the host; ordering
follows calls made by that host, including while a byte sequence is incomplete.

On Unix, `RawMode::acquire` takes an exclusively borrowed, already-open terminal handle;
it never opens a device or starts a process. `size` queries that same handle.
`close` reports restoration failure; dropping the guard attempts restoration on
normal return, cancellation and unwinding. Abrupt process termination and an OS
restoration failure cannot be repaired by Drop. The caller owns handle lifetime,
read scheduling and cancellation, and must prevent concurrent mode changes through duplicated handles.

## Give the events to a checked program

```rust
let mut input = Decoder::new();
input.feed(bytes_the_host_read)?;
input.resize(24, 80)?;
input.finish()?;
let settled = run_program(&program, input, CommandSteps::ForInput)?;
```

`run_program` runs a single-file `fn main() -> i64`. The module must permit
`process.stdin.read` and may also permit `process.stdout.write` and
`process.stderr.write`. Any other permit is `RunError::Authority`, before the
program runs. The program gets no arguments, files, clock, environment,
network, process or terminal. Its output is returned to the host, which decides
whether to write it to a terminal.

A decoder that has failed returns its own error. One that has not ended, or has
already given an event away, returns `Error::Incomplete`.

[`examples/terminal_events.spx`](../examples/terminal_events.spx) is a complete
consumer. Its `decode` returns a `variant TerminalEvent`; replace `render` to
act on the events. It prints byte counts and checksums rather than pasted text
or replies, which could hold control sequences.

## Run an application between events

```rust
let grant = SessionGrant::new(Duration::from_millis(250));
let result = session::run_terminal(&program, grant, &mut terminal, &cancellation)?;
```

`terminal_events::session::run_terminal` runs one `fn main() -> i64` on a
terminal that the host has opened with `O_NONBLOCK`. The host must prevent
other readers and flag changes through duplicate descriptors. A blocking
descriptor is refused before raw mode. The module must permit `fs.read`
and may add only `process.stdout.write`.

- `file_read_text("terminal/event")` waits for the next event and returns one
  record. The path names no file: the session's provider opens nothing and
  answers every other path with `AUTHORITY_DENIED`. `file_status` of the path
  is 6 and takes no event.
- Each completed write reaches the terminal at once.
- Local variables keep their values between reads, because it is one run.

A record has the [transcript format](#transcript-format) without the header.
A session adds three tags:

| Tag | Meaning | Payload |
| --- | --- | --- |
| `i` | No event within the granted wait | empty |
| `f` | Input failed; the last record | `capacity`, `invalid` or `io` |
| `k` | The host cancelled; the last record | empty |

`e`, `f` and `k` are final. Another read after one fails with
`semaprax.filesystem.v1` code 5. The first record of a terminal with a known
size is `z`; the size is checked again at least every 20 ms while a read waits.

[`examples/terminal_app.spx`](../examples/terminal_app.spx) keeps a typed line
and a key count. It prints pastes and replies by name only. Event bytes are
data to the host in every case: no record selects a host action. A program
that prints them itself can still send control sequences to the terminal.

The result holds the program's outcome, `end` and `restored`:

- `end` says how the input ended, also when the program returns 0 after a
  failure.
- `restored` reports the mode restoration separately, so a restoration failure
  does not hide `end`. Modes are restored on return, error, cancellation and
  unwinding.

Without a grant, with other permits, or when already cancelled, `run_terminal`
returns before it uses the handle.

An oversized or malformed reply delivers none of its bytes. The host then
discards input until 50 ms pass in silence, for at most 500 ms. A later
reader may receive bytes sent after that interval. Close a dedicated
pseudo-terminal after refusal if the sender is untrusted.

`session::run_script` runs the same program on a list of byte chunks, resizes,
timeouts, cancellation and failures. It uses no terminal, clock or thread, and
equal scripts give equal results.

| Resource | Limit |
| --- | --- |
| Wait for one read | 1 ms to 60 s, chosen by the host |
| Records of one session, timeouts included | 4,096 |
| Input | the decoder limits above, for the whole session |
| Terminal that takes no output | 1 s without progress, then `Io(TimedOut)` |

## Transcript format

The transcript is UTF-8: the line `semaprax.terminal-events.v1`, then one
record for each event. A record is a tag byte, the payload length in bytes as
canonical decimal, `:`, the payload and a newline. The length delimits the
payload, so a paste may hold colons and newlines.

| Tag | Event | Payload |
| --- | --- | --- |
| `c` | Character | one Unicode scalar |
| `t` | Ctrl-letter | `a` to `z` |
| `u`, `d`, `l`, `r` | Up, Down, Left, Right | empty |
| `n`, `b`, `x` | Enter, Backspace, Escape | empty |
| `p` | Paste | 0 to 4,096 bytes |
| `q` | Reply | the complete CSI, OSC, DCS or APC sequence, at most 4,096 bytes |
| `z` | Resize | `<rows>x<columns>`, each 1 to 65,535 |
| `e` | End | empty; exactly once, last |

The example checks the header, every length, tag and payload shape, the event
count and the final end record before it writes anything. It checks reply
framing, payload bytes and terminators using the same bounds as the host.
It exits 2 without output for a malformed transcript. Bytes that are not UTF-8, or
a length that splits a character, may instead end the run with a checked
failure, also without output.

A transcript is plain input and proves nothing about its origin. Any caller of
`semaprax run` can supply one on standard input; that grants no terminal access.

## Limits

- With `run_program` the program sees a finished batch and no state survives
  between runs. Use a session to wait for the next key.
- Both routes use the reference interpreter. Native C11, Web and `semaprax run`
  have no session: there `terminal/event` is an ordinary relative file path.
- `run_terminal` exists on Unix. Its regression targets a macOS
  pseudo-terminal; Linux is not verified. `run_script` has no platform limit.
- Cancellation is noticed within about 20 ms while a read or write waits, and
  ends output as well. It does not interrupt a computing program; the step
  budget bounds that.
- An incomplete sequence other than a lone Escape stays pending across
  timeouts, and later keys count as part of it.
- Input that has been read but not delivered when the program stops is lost.
- The program cannot choose the wait of a single read or change the modes.
- Windows raw mode, terminal signal handlers, automatic resize notifications
  and a language-level terminal operation are unsupported.

## Verification

Focused regression: `cargo test --locked -p semaprax --test useful_data terminal_events:: -- --test-threads=1`
with Unix PTY availability. Sessions: the same command with `terminal_app::`. Follow the repository's memory and scratch policy.
