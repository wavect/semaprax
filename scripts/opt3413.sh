#!/usr/bin/env bash
# Compile-only probes against one freshly built calculator callback SDK.
set -euo pipefail
if [[ $# != 2 || $1 != /* || $2 != /* || ${RUSTC:-} != /* ]]; then
    echo 'Set absolute RUSTC and pass absolute consumer deps and fresh scratch paths.' >&2
    exit 2
fi
deps=$1
scratch=$2
shopt -s nullglob
libs=("$deps"/libsemaprax_generated_native_rust_sdk-*.rlib)
[[ ${#libs[@]} == 1 && -f ${libs[0]} && -x $RUSTC ]]
mkdir -m 700 "$scratch"
cd "$scratch"
export TMPDIR="$scratch"

probe() {
    local name=$1 expected=$2 status=0
    {
        cat <<'RUST'
use semaprax_generated_native_rust_sdk::{Callbacks, NativeRustSdk, NativeRustSdkImportResult};
fn adjust(value: i64) -> NativeRustSdkImportResult<i64> {
    NativeRustSdkImportResult::Success(value + 1)
}
fn main() {
RUST
        cat
        echo '}'
    } > "$name.rs"
    "$RUSTC" --edition=2021 --crate-name callback_probe --emit=metadata --error-format=json \
        -L "dependency=$deps" --extern "semaprax_generated_native_rust_sdk=${libs[0]}" \
        "$name.rs" -o "$name.rmeta" 2>"$name.jsonl" || status=$?
    python3 -IB - "$name" "$expected" "$status" <<'PY'
import json
import sys
name, expected, status = sys.argv[1:]
with open(name + ".jsonl", encoding="utf-8") as log:
    errors = [d for d in map(json.loads, log) if d["level"] == "error"]
if expected == "ok":
    valid = status == "0" and not errors
else:
    codes = [d["code"]["code"] for d in errors if d.get("code")]
    valid = status == "1" and codes == [expected] and all(
        d.get("code") or d["message"].startswith("aborting due to ") for d in errors
    )
if not valid:
    raise SystemExit(f"{name} expected {expected}, got status {status}, see {name}.jsonl")
print(f"{name} {expected}")
PY
}

probe positive ok <<'RUST'
    let mut sdk = NativeRustSdk::new(Callbacks { adjust }, &[]).unwrap();
    {
        let mut apply = sdk.apply_callback();
        assert_eq!(apply(19, 22), Ok(42));
    }
    assert_eq!(sdk.apply(19, 22), Ok(42));
RUST

probe simultaneous E0499 <<'RUST'
    let mut sdk = NativeRustSdk::new(Callbacks { adjust }, &[]).unwrap();
    let mut apply = sdk.apply_callback();
    let _ = sdk.apply(19, 22);
    let _ = apply(19, 22);
RUST

probe signature E0271 <<'RUST'
    fn loses_status(_: impl FnMut(i64, i64) -> i64) {}
    let mut sdk = NativeRustSdk::new(Callbacks { adjust }, &[]).unwrap();
    loses_status(sdk.apply_callback());
RUST

probe transfer E0277 <<'RUST'
    let mut sdk = NativeRustSdk::new(Callbacks { adjust }, &[]).unwrap();
    let mut apply = sdk.apply_callback();
    std::thread::scope(|s| { s.spawn(move || apply(19, 22)); });
RUST

probe escape E0597 <<'RUST'
    let mut apply;
    {
        let mut sdk = NativeRustSdk::new(Callbacks { adjust }, &[]).unwrap();
        apply = sdk.apply_callback();
    }
    let _ = apply(19, 22);
RUST
