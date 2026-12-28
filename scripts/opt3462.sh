#!/usr/bin/env bash
# Compile the untouched and edited --rust-callbacks templates against the same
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
"$sdk" preview --rust-callbacks --stdin --export calculator.apply --import host.double \
    --import host.adjust --capability host.math < examples/calculator-rust/functions/math.spx > "$scratch/blank.rs"
cd "$scratch"
# Replace only the two fallback expressions, preserving the complete
# generated factory, its closure parameter types and its checked names.
python3 -IB - <<'PY'
from pathlib import Path

src = Path("blank.rs").read_text()
failure = "NativeRustSdkImportResult::HostFailure"
assert src.count(failure) == 2
assert "pub fn callbacks() -> impl NativeRustSdkImports {" in src
start, between, end = src.split(failure)
for field, prefix in [("adjust", start), ("double", between)]:
    signature = f"{field}: |arg_0: i64| -> NativeRustSdkImportResult<i64> {{"
    assert signature in prefix

def body(op):
    return f"arg_0.{op}(2).map_or({failure}, NativeRustSdkImportResult::Success)"

Path("edited.rs").write_text(start + body("checked_add") + between + body("checked_mul") + end)
PY
cat > main.rs <<'RUST'
#![forbid(unsafe_code)]
mod blank;
mod edited;
use semaprax_generated_native_rust_sdk::{
    remaining_crossings, NativeRustSdk, NativeRustSdkAdmissionError, NativeRustSdkCallError,
};
fn main() {
    assert!(matches!(
        NativeRustSdk::new(blank::callbacks(), &[]),
        Err(NativeRustSdkAdmissionError)
    ));
    let mut blank = NativeRustSdk::new(blank::callbacks(), &["host.math"]).unwrap();
    let failed = Err(NativeRustSdkCallError::HostFailed);
    assert_eq!(blank.apply(20), failed);
    assert_eq!(remaining_crossings(&blank), 4096 - 2);

    let mut edited = NativeRustSdk::new(edited::callbacks(), &["host.math"]).unwrap();
    // Overflow in double stops before adjust. MAX / 2 reaches adjust and
    // overflows there. Both failures leave the same bridge usable.
    assert_eq!(edited.apply(i64::MAX), failed);
    assert_eq!(remaining_crossings(&edited), 4096 - 2);
    assert_eq!(edited.apply(i64::MAX / 2), failed);
    assert_eq!(remaining_crossings(&edited), 4096 - 2 - 3);
    assert_eq!(edited.apply(20), Ok(42));
    assert_eq!(remaining_crossings(&edited), 4096 - 2 - 3 - 3);
}
RUST
"$RUSTC" --edition=2021 -Dwarnings -L "dependency=$deps" \
    --extern "semaprax_generated_native_rust_sdk=${libs[0]}" main.rs -o callbacks
./callbacks
echo 'Rust callbacks passed capability denial, default refusal, both checked overflows and recovery to 42'
