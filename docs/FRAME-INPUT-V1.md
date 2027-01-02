# Frame Input v1

Audience: authors of animations and simulations, and host integrators.

This host convention uses existing scalar exports. Local replay of the
28-step fixture agreed after every step on the interpreter, native Rust,
Node and Chromium 151.0.7922.34. The checks cover the example and its
generated bindings. They do not establish hosted or release readiness.

A host passes each frame as ordinary `i64` arguments to a pure checked
function. The function returns the next state. The host keeps the last accepted
frame and that state, and replaces both only after a successful call.
[`examples/frame-input`](../examples/frame-input)
uses one `frame.update` from Rust and from a browser.

## The frame

| Value | Unit | Rule |
| --- | --- | --- |
| `sequence` | count | 0 for the first tick, then exactly one more than the last accepted frame |
| `elapsed_us` | microseconds | running time of this session, excluding pauses. The last accepted value plus `delta_us` |
| `delta_us` | microseconds | 0 through 250,000 |
| `mode` | code | 0 run, 1 pause, 2 cancel |

`frame.update` takes `previous_sequence`, `previous_elapsed_us`,
`previous_mode`, the four values above and `world`, in that order. A new session
starts with `-1, 0, 0` as its previous frame. These eight parameters are the
limit of both scalar profiles, so the state is one `i64`. The example packs a
position and a direction into it.

The values are fixed for the whole call. The module has no effects and cannot
read a clock. `clock_read` is unchanged and still gives a command one epoch value
per run.

## Transitions

| Case | Behavior |
| --- | --- |
| First tick | `sequence`, `elapsed_us` and `delta_us` are 0. The state does not change |
| Pause | A frame with mode 1 and delta 0. The state does not change. Submit any time still owed as a run frame first |
| Resume | A frame with mode 0 and delta 0. Time spent paused never reaches the state |
| Large delta | Above 250,000 it is refused, never clamped. The host sends several frames, or a pause and a resume |
| Duplicate, gap or reordering | Refused. The expected sequence number stays the same |
| Delta that disagrees with the elapsed time, or is negative | Refused |
| Overflow | `elapsed_us` and `sequence` may reach the largest `i64`. A wrapped value is negative and is refused. A session at the last sequence number has to end |
| Cancel | A frame with mode 2 and delta 0. The state does not change, and every later frame is refused |

Each refusal is a `requires` failure with domain `semaprax.contract.v1` in the
interpreter and the Web package, and class `Contract` in the Rust SDK. No state is
returned, so there is nothing to publish. The JavaScript binding throws for a
`bigint` outside `i64`, before the call.

Cancellation acts between updates. It does not interrupt a running call.

## Hosts

The [Rust host](../examples/frame-input/rust-host)
selects one export and grants no capability. The
[browser page](../examples/frame-input/app.mjs)
turns `requestAnimationFrame` timestamps into frames. Both keep the previous
frame in a session object, so two sessions share nothing. The host alone decides
when to call.

## Replay

Each frame uses one line in the form `session sequence elapsed_us delta_us mode`. A
line `restore session sequence elapsed_us mode world` starts a session from a
saved point. Replays print `session world` or `session refused` for each frame.
The page shows its own trace after Cancel, in the same format.

```sh
cargo test --locked -p semaprax-native-rust-interop --test project_sdk_cli frame_input:: -- --test-threads=1
```

The committed trace has irregular spacing, interleaved sessions and each refusal
above. The test compares every step with the same expected lines in the
interpreter, in the generated Web package under Node, and in the native Rust
host. The native case needs `CARGO`, `RUSTC`, `CLANG` and `SEMAPRAX_ARCHIVER` and
otherwise returns early with a message, which `--nocapture` shows.

## Limits

- The contract is repeated in each update function. There is no `Frame` type at
  the host boundary, because scalar exports admit no record parameter.
- State is one `i64`. Larger state needs another export profile.
- The host is trusted to keep the last accepted frame. A host that restores an
  old one can replay from there without detection.
- The example is exact in integer microseconds. An update that uses floating
  point or rounds each step can depend on how the time was divided.
- The committed Web regression runs under Node. The separate Chromium check
  also exercised the pause, resume and cancel controls and replayed the recording.
- The page stops after 10,000 recorded frames.
