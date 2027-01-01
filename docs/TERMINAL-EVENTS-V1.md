# Terminal Events v1

Status: host-side facility with locally run focused tests.

Audience: host integrators and compiler contributors.

The host supplies an event transcript under the `process.stdin.read`
grant. Eleven focused tests passed locally, including raw-mode restoration
on a macOS pseudo-terminal. There is no SEMAPRAX terminal
operation, native ABI, Wasm import, process launcher, or implicit terminal
grant.

The host owns the terminal. It decodes bytes into events, ends the sequence and
then runs the program on all of it. The program never receives a handle.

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

- The program sees a finished batch. It cannot wait for the next key, answer
  the terminal or change its mode while it runs. A host can run a program once
  per batch, but no program state survives between runs.
- `run_program` uses the reference interpreter. The focused regression does not
  cover the example on native C11 or Web.
- Windows raw mode, terminal signal handlers, automatic resize notifications
  and a language-level terminal operation are unsupported.

## Verification

Focused regression: `cargo test --locked -p semaprax --test useful_data terminal_events:: -- --test-threads=1`
with Unix PTY availability. Follow the repository's memory and scratch policy.
