#!/usr/bin/env bash
# Compile-only probes against the SDK built by opt3466.sh (pass its target/debug/deps).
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
use semaprax_generated_native_rust_sdk::{checked_callback, Functions, NativeRustSdk};
fn main() {
    let host = Functions { double: |value: i64| value };
    let mut sdk = NativeRustSdk::new(host, &["host.math"]).unwrap();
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
    use semaprax_generated_native_rust_sdk::preflight::PreflightError;
    {
        let mut step = checked_callback::step12(&mut sdk);
        let _: Result<i64, PreflightError> = step(42);
    }
    let _ = checked_callback::limit(&mut sdk)(42);
RUST

probe simultaneous E0499 <<'RUST'
    let mut step = checked_callback::step12(&mut sdk);
    let _ = checked_callback::limit(&mut sdk)(42);
    let _ = step(42);
RUST

probe signature E0271 <<'RUST'
    fn loses_status(_: impl FnMut(i64) -> i64) {}
    loses_status(checked_callback::step12(&mut sdk));
RUST
