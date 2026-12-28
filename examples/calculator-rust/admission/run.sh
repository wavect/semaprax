#!/bin/sh
# From the repository root with the documented native builder tools selected.
set -eu
sdk=${SEMAPRAX_NATIVE_RUST_SDK:-semaprax-native-rust-sdk}
examples=examples/calculator-rust
root=$(mktemp -d "${TMPDIR:-/tmp}/semaprax-admission.XXXXXXXX")
trap 'rm -rf "$root"' EXIT
export TMPDIR="$root"
"$sdk" source --stdin --output "$root/generated-sdk" \
    --export calculator.add --export calculator.divide <examples/calculator.spx >"$root/exports.json"
"$sdk" source --stdin --output "$root/callback-sdk" \
    --export calculator.apply --import host.double --import host.adjust \
    --capability host.math <"$examples/functions/math.spx" >"$root/roundtrip.json"

prepare() {
    dest="$root/$1"
    mkdir -p "$dest/src"
    cp "$examples/$1/Cargo.toml" "$dest/"
    cp "$examples/admission/measure.rs" "$dest/src/"
    cp "$examples/admission/$2.rs" "$dest/src/main.rs"
    export CARGO_TARGET_DIR="$dest/target"
    cargo generate-lockfile --manifest-path "$dest/Cargo.toml" --offline
    cargo build --manifest-path "$dest/Cargo.toml" --offline --locked --release --jobs 1
}
prepare consumer exports
prepare callback-consumer roundtrip

echo "route,pair,calls,fresh_ns,retained_ns,checksum"
"$root/consumer/target/release/semaprax-calculator-rust-consumer"
"$root/callback-consumer/target/release/semaprax-calculator-rust-callback-consumer"
