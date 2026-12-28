#!/usr/bin/env bash
# Compile the untouched and edited --rust-host templates against the same
# mixed calculator SDK used by the functions consumer. No tool discovery.
set -euo pipefail
if [[ $# != 3 || $1 != /* || $2 != /* || $3 != /* || ${RUSTC:-} != /* ]]; then
    echo 'Set absolute RUSTC and pass absolute SDK CLI, consumer deps and fresh scratch paths.' >&2
    exit 2
fi
sdk=$1
deps=$2
scratch=$3
shopt -s nullglob
libs=("$deps"/libsemaprax_generated_native_rust_sdk-*.rlib)
[[ ${#libs[@]} == 1 && -f ${libs[0]} && -x $sdk && -x $RUSTC ]]
mkdir -m 700 "$scratch"
export TMPDIR="$scratch"
"$sdk" preview --rust-host --stdin --export calculator.apply --import host.double \
    --import host.adjust --capability host.math < examples/calculator-rust/functions/math.spx > "$scratch/blank.rs"
cd "$scratch"
# A user edits only the two callback bodies. Keep the emitted signatures
# and trait implementation intact, including their order and argument names.
python3 -IB - <<'PY'
from pathlib import Path
src = Path("blank.rs").read_text()
failure = "NativeRustSdkImportResult::HostFailure"
assert src.count(failure) == 2
assert src.index("fn spx_host_dot_adjust(") < src.index("fn spx_host_dot_double(")
start, between, end = src.split(failure)
def body(op):
    return (f"arg_0.{op}(2).map_or(NativeRustSdkImportResult::HostFailure, "
            "NativeRustSdkImportResult::Success)")
src = start + body("checked_add") + between + body("checked_mul") + end
Path("edited.rs").write_text(src)
PY
cat > main.rs <<'RUST'
#![forbid(unsafe_code)]
mod blank;
mod edited;
use semaprax_generated_native_rust_sdk::{NativeRustSdk, NativeRustSdkCallError};
fn main() {
    assert!(NativeRustSdk::new(blank::Host, &[]).is_err());
    let mut blank = NativeRustSdk::new(blank::Host, &["host.math"]).unwrap();
    assert_eq!(blank.apply(20), Err(NativeRustSdkCallError::HostFailed));
    let mut edited = NativeRustSdk::new(edited::Host, &["host.math"]).unwrap();
    assert_eq!(edited.apply(i64::MAX), Err(NativeRustSdkCallError::HostFailed));
    assert_eq!(edited.apply(20), Ok(42));
}
RUST
"$RUSTC" --edition=2021 -Dwarnings -L "dependency=$deps" \
    --extern "semaprax_generated_native_rust_sdk=${libs[0]}" main.rs -o host
./host
echo 'Rust host template passed admission, default refusal, checked overflow and recovery to 42'
