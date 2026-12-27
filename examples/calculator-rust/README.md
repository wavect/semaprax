# Rust calculator consumer

This standalone example has two phases. The setup package calls the public
SEMAPRAX Native Rust SDK builder for `../calculator.spx`. The consumer package
then depends only on the generated `semaprax-generated-native-rust-sdk` package at
`../generated-sdk`; it has no source or workspace dependency on the SEMAPRAX
compiler.

The hosted public-SDK gate copies this directory to a fresh temporary
directory, builds `generated-sdk` there, and runs the consumer with Cargo in
locked offline mode. The repository intentionally does not contain generated
SDK artifacts.

`build-script-consumer/` is the RI-10 prepared-only ordinary Cargo route. Its
build script stages one explicitly prepared SDK in `OUT_DIR` and never starts
the SEMAPRAX compiler or nested Cargo. Its own README records the clean
consumer command and the tracked-input rebuild contract.

The same gate builds `callback-sdk` from `callback.spx` and runs the separate
callback consumer. Its host implements only the stable-ID-derived callback
method and returns the generated closed import-result type.

The additive `project` setup mode accepts an authenticated Project Manifest v1
path and emits `generated-project-sdk`. The separate `project-consumer` uses
all six stable-ID exports selected by
`../calculator-project/semaprax.toml`. The Project integration gate builds and
runs this consumer before and after a daemon-applied display rename, with the
daemon shut down before the second build. The two packages intentionally bind
different Project and source revisions; the evidence compares their public
stable-ID behavior, not whole-package bytes.

On macOS, one local setup invocation is:

```sh
RUSTC=/opt/homebrew/bin/rustc \
CLANG=/usr/bin/clang \
SEMAPRAX_ARCHIVER=/usr/bin/libtool \
cargo run --locked --offline --manifest-path examples/calculator-rust/Cargo.toml -- \
  project "$(pwd)/examples/calculator-project/semaprax.toml" \
  "$(pwd)/examples/calculator-rust/generated-project-sdk"
```

Darwin deliberately admits `/usr/bin/libtool -static -D`; `ar` and `llvm-ar`
are not substitutes for that frozen archive plan. The generated directory is
local evidence and must not be committed.

## Build the callback SDK directly from stdin

With the builder binary on `PATH` and the platform tools configured as above,
run these commands from the repository root. Set `WORK` to an existing fresh
absolute directory on the build volume. Copy the consumer package with its
relative dependency intact, then create its lockfile offline after publication.

```sh
cp -R examples/calculator-rust/callback-consumer "$WORK/callback-consumer"
semaprax-native-rust-sdk source --stdin \
  --export calculator.callback.apply --import calculator.callback.adjust \
  --output "$WORK/callback-sdk" < examples/calculator-rust/callback.spx
cargo generate-lockfile --offline --manifest-path "$WORK/callback-consumer/Cargo.toml"
cargo run --locked --offline --manifest-path "$WORK/callback-consumer/Cargo.toml"
```

The first command after the copy prints a JSON receipt for the generated
SDK. Its output directory must be absent. The example import has an empty
effect set, so no `--capability` is needed. The Rust consumer calls the
checked SEMAPRAX export, which calls the Rust host. The consumer also
checks semantic and host failures, an invalid status class and a caught
callback panic before printing `42`. Use a fresh directory to repeat the
build. The CLI uses the same [Native Rust SDK](../../docs/NATIVE-RUST-INTEROP-V1.md)
as the setup package.

## Call the SDK with a local Rust callback

The two IDs selected above end in `apply` and `adjust`. The generated
adapter accepts a plain function or a closure that borrows local state.

```rust
use semaprax_generated_native_rust_sdk::{Callbacks, NativeRustSdk, NativeRustSdkImportResult};

let mut calls = 0;
{
    let mut sdk = NativeRustSdk::new(Callbacks {
        adjust: |value: i64| {
            calls += 1;
            NativeRustSdkImportResult::Success(value + 1)
        },
    }, &[]).unwrap();
    assert_eq!(sdk.apply(19, 22), Ok(42));
}
assert_eq!(calls, 1);
```

The [consumer](callback-consumer/src/main.rs) also checks overflow before
callback dispatch, host failure and a caught panic. The SDK still requires
explicit capabilities. For duplicate or reserved ID tails, use the encoded
export method and implement `NativeRustSdkImports` as shown by `Host`.
