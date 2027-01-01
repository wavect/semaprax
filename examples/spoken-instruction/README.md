# A spoken field instruction

[The checked source](instruction.spx) asks a host to say “Scan the label.”
Call `field.announce` through the Rust SDK with a voice number, a byte
ceiling and a cost ceiling in micros. The ordinary `main` does nothing.
The [offline driver](../../tests/agent_runtime_v1/speech.rs) supplies a
scripted adapter. Its samples test the channel and are not synthesized speech.

1. The host grants an `AdapterInvocationCapability` and creates a
   `SpeechSession` with an agreed provider profile, voice, price and limits.
   Only cooperative cancellation and 16 kHz mono signed PCM16 LE are supported.
2. The program yields a UTF-8 request. The SDK validates the request and
   receipt schema and checks the adapter's offer before reserving one call
   and the fixed price per UTF-8 byte. The session retains charges even
   when a dispatched operation fails. Sessions are in memory.
3. The adapter pushes chunks into a bounded sink. An empty response, partial
   frame, overrun or cancellation prevents publication. The program receives
   status, frame count, sample rate and quoted cost. Only completion with
   zero releases a recording to the host. Playback needs separate authority.
4. Save only `SpeechUsage` for telemetry. Treat the recording as sensitive.
   Explicit replay requires the same request and offer and repeats source
   acceptance. The receipt carries the original quote while usage records
   zero new cost. A mismatch never contacts a provider.

Run `cargo test --locked -p semaprax --test agent_runtime_v1 speech::`
for the fixture. The example grants no network or device access. See
[std.audio](../../std/audio/README.md) for WAV handling.
