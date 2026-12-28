#!/usr/bin/env bash
# Verify --rust-state with the ordinary calculator SDK and a separate
# build whose two import IDs end in read. Run from the repository root.
set -euo pipefail
if [[ $# != 4 || $1 != /* || $2 != /* || $3 != /* || $4 != /* || ${RUSTC:-} != /* ]]; then
    echo 'Set absolute RUSTC and pass absolute SDK CLI, ordinary deps, qualified deps and fresh scratch paths.' >&2
    exit 2
fi
sdk=$1
scratch=$4
shopt -s nullglob
mkdir -m 700 "$scratch"
export TMPDIR="$scratch"
source_file=examples/calculator-rust/functions/math.spx
sed -e 's/host[.]double/left.read/g' -e 's/host[.]adjust/right.read/g' "$source_file" > "$scratch/qualified.spx"

verify_state() {
    local deps=$1 dir=$2 source_path=$3 first=$4 second=$5
    local libs=("$deps"/libsemaprax_generated_native_rust_sdk-*.rlib)
    [[ ${#libs[@]} == 1 && -f ${libs[0]} ]]
    mkdir "$dir"
    "$sdk" preview --rust-state --stdin --export calculator.apply \
        --import "$second" --import "$first" --capability host.math < "$source_path" > "$dir/blank.rs"
    # Keep both closure signatures and the factory. Give the editable
    # state an event log and use checked arithmetic in each callback.
    python3 -IB - "$dir" <<'PY'
from pathlib import Path
import sys

root = Path(sys.argv[1])
s = (root / "blank.rs").read_text()
assert s.count("pub struct State {}") == 1
s = s.replace("pub struct State {}", "pub struct State { pub calls: Vec<(&'static str, i64)> }")
failure = "NativeRustSdkImportResult::HostFailure"
assert s.count(failure) == 2
for keys, label, op in [(("double", "spx_left_dot_read"), "left", "mul"),
                        (("adjust", "spx_right_dot_read"), "right", "add")]:
    fields = [k for k in keys if k + ": |state: &mut State, arg_0: i64|" in s]
    assert len(fields) == 1
    pos = s.index(failure, s.index(fields[0] + ": |"))
    s = (s[:pos] + f'state.calls.push(("{label}", arg_0));\n'
         + f'            arg_0.checked_{op}(2).map_or({failure}, NativeRustSdkImportResult::Success)'
         + s[pos + len(failure):])
(root / "edited.rs").write_text(s)
PY
    cat > "$dir/main.rs" <<'RS'
#![forbid(unsafe_code)]
mod blank;
mod edited;
use semaprax_generated_native_rust_sdk::{
    remaining_crossings, NativeRustSdk, NativeRustSdkAdmissionError, NativeRustSdkCallError,
};

fn main() {
    let mut state = blank::State::default();
    let mut sdk = NativeRustSdk::new(blank::callbacks(&mut state), &["host.math"]).unwrap();
    let failed = Err(NativeRustSdkCallError::HostFailed);
    assert_eq!(sdk.apply(20), failed);
    assert_eq!(remaining_crossings(&sdk), 4094);

    let mut state = edited::State::default();
    assert!(matches!(
        NativeRustSdk::new(edited::callbacks(&mut state), &[]),
        Err(NativeRustSdkAdmissionError)
    ));
    assert!(state.calls.is_empty());
    {
        let mut sdk = NativeRustSdk::new(edited::callbacks(&mut state), &["host.math"]).unwrap();
        assert_eq!(sdk.apply(i64::MAX), failed);
        assert_eq!(sdk.apply(i64::MAX / 2), failed);
        assert_eq!(sdk.apply(20), Ok(42));
        assert_eq!(remaining_crossings(&sdk), 4088);
    }
    assert_eq!(state.calls, [
        ("left", i64::MAX),
        ("left", i64::MAX / 2), ("right", i64::MAX - 1),
        ("left", 20), ("right", 40),
    ]);
}
RS
    "$RUSTC" --edition=2021 -Dwarnings -L "dependency=$deps" \
        --extern "semaprax_generated_native_rust_sdk=${libs[0]}" "$dir/main.rs" -o "$dir/check"
    "$dir/check"
    echo "$first and $second passed default refusal, admission, ordered calls and recovery to 42"
}
verify_state "$2" "$scratch/ordinary" "$source_file" host.double host.adjust
verify_state "$3" "$scratch/qualified" "$scratch/qualified.spx" left.read right.read
