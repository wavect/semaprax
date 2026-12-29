# Call an owned-byte API from Rust

The [consumer](consumer/src/main.rs) passes byte slices to three exports
in [owned_data.spx](owned_data.spx). It checks copied bytes, optional
payloads and a payload result with application error `-7`. Running the
source's `main` alone returns zero and leaves the SDK unbuilt.

## Preview and run

From the repository root, build the SDK CLI with a populated Cargo cache.
Use a trusted absolute `TMPDIR` on your build volume.

```sh
cargo build --locked --offline -p semaprax-native-rust-interop \
  --bin semaprax-native-rust-sdk --target-dir target/owned-tools
export PATH="$PWD/target/owned-tools/debug:$PATH"
```

Preview the selected methods before configuring native tools.

```sh
semaprax-native-rust-sdk preview-owned --stdin \
  --export frame.payload --export frame.payload-maybe --export frame.payload-result \
  < examples/owned-data-rust/owned_data.spx
```

Configure the native compiler and archiver for your host
([macOS instructions](../calculator-rust/README.md#configure-macos-builds)).
Copy the consumer into a private directory so its relative dependency
`../generated-sdk` points to a fresh destination. Generate the consumer
lockfile offline after the SDK is available.

```sh
(
  set -e
  umask 077
  work=$(mktemp -d "${TMPDIR:?set an absolute TMPDIR}/owned-rust.XXXXXXXX")
  trap 'rm -rf "$work"' EXIT
  cp -R examples/owned-data-rust/consumer "$work/consumer"
  semaprax-native-rust-sdk owned --stdin \
    --export frame.payload --export frame.payload-maybe --export frame.payload-result \
    --output "$work/generated-sdk" < examples/owned-data-rust/owned_data.spx
  cd "$work/consumer"
  cargo generate-lockfile --offline
  cargo run --locked --offline
)
```

Expect a JSON build receipt followed by `42` from the consumer. Compare
`source_digest` and `descriptor_digest` with the preview for the same
input and selection. See the [standalone owned-data contract](../../docs/NATIVE-RUST-INTEROP-V1.md#standalone-owned-data-from-stdin)
for the scope of that evidence.

For the focused replay, run
`python3 scripts/opt3567.py /absolute/path/to/semaprax-native-rust-sdk`
from the repository root with the same native tools configured.
