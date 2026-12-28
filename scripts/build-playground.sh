#!/usr/bin/env bash
# Builds the browser playground (docs/PLAYGROUND-V1.md) into a new directory
# that any static web server can serve.
set -euo pipefail

if [[ $# -ne 1 || -e "$1" ]]; then
  echo "usage: scripts/build-playground.sh <new directory>" >&2
  exit 2
fi
root=$(cd "$(dirname "$0")/.." && pwd)
crate="$root/crates/semaprax-playground"
target=${CARGO_TARGET_DIR:-"$root/target/playground"}

# PLAYGROUND_CARGO_ARGS holds further cargo arguments, such as `--offline`.
# shellcheck disable=SC2086
cargo build --release --target wasm32-unknown-unknown --target-dir "$target" \
  --manifest-path "$crate/Cargo.toml" ${PLAYGROUND_CARGO_ARGS:-}

mkdir -p "$1"
cp -R "$crate/web/." "$1/"
cp "$target/wasm32-unknown-unknown/release/semaprax_playground.wasm" "$1/"
wc -c "$1/semaprax_playground.wasm"
