# Frame input

A marker moves between two ends at one track length per second.
[One checked function](frame.spx) advances it, from a browser page and from a
native Rust host. The [frame contract](../../docs/FRAME-INPUT-V1.md) defines the
arguments, pause, cancellation and refusals.

Run these commands from the repository root. Set `SPX` to the compiler,
`SDK_BUILDER` to `semaprax-native-rust-sdk`, and `WORK` to an empty absolute
directory.

## Browser

```sh
cp examples/frame-input/index.html examples/frame-input/*.mjs "$WORK/"
"$SPX" build examples/frame-input/frame.spx --target web \
  --export frame.position --export frame.update -o "$WORK/generated"
python3 -m http.server --bind 127.0.0.1 --directory "$WORK"
```

Open the printed address. Press **Cancel** to see the recorded trace. Save it
to a file and replay it offline.

```sh
node "$WORK/replay.mjs" "$WORK/generated" trace.txt
```

## Rust

The builder needs `RUSTC`, `CLANG` and `SEMAPRAX_ARCHIVER`.

```sh
cp -R examples/frame-input/rust-host "$WORK/"
"$SDK_BUILDER" source --stdin --export frame.update \
  --output "$WORK/generated-sdk" < examples/frame-input/frame.spx
cargo run --offline --manifest-path "$WORK/rust-host/Cargo.toml" < examples/frame-input/trace.txt
```

Both replays print the same line for each frame of [the trace](trace.txt).
