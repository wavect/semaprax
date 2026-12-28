#!/usr/bin/env bash
# From the repository root, with the SDK's absolute tool paths configured.
set -euo pipefail
if [[ $# != 2 || $1 != /* || $2 != /* || ! -x $1 ]]; then
    echo 'Pass the absolute SDK CLI path and a fresh absolute scratch path.' >&2
    exit 2
fi
sdk=$1
root=$2
mkdir -m 700 "$root"
export TMPDIR="$root" CARGO_TARGET_DIR="$root/target"
mkdir -p "$root/consumer/src"
cp examples/calculator-rust/callback-consumer/Cargo.toml "$root/consumer/"
cd "$root"
cat > example.spx <<'SPX'
module example;
permit { host.math }
@id("host.math")
interface HostMath permits { host.math } {
    @id("right.read")
    import rust fn offset() -> i64 effects { host.math } failure infallible;
    @id("left.read")
    import rust fn difference(left: i64, right: i64) -> i64
        effects { host.math } failure infallible;
}
@id("example.apply")
fn apply(a: i64, b: i64) -> i64 uses { host.math } { difference(a, b) + offset() }
@id("example.main")
fn main() -> i64 { 0 }
SPX

selection=(--stdin --export example.apply --import right.read --import left.read --capability host.math)
"$sdk" preview --rust-named "${selection[@]}" < example.spx > consumer/src/blank.rs
"$sdk" source "${selection[@]}" --output "$root/callback-sdk" < example.spx > sdk.json

# Keep the emitted names, typed reads and adapter signatures intact.
python3 -IB - <<'PY'
from pathlib import Path

src = Path("consumer/src/blank.rs").read_text()
assert "pub fn callbacks() -> impl NativeRustSdkImports {" in src
assert "QualifiedCallbacks {" in src
failure = "NativeRustSdkImportResult::HostFailure"
assert src.count(failure) == 2
for side, reads, result in [
    ("left", ["let _: i64 = args.left;", "let _: i64 = args.right;"], "args.left - args.right"),
    ("right", ["let _ = args;"], "1"),
]:
    field = f"spx_{side}_dot_read"
    start = f"{field}: callback_args::{field}::bind(|args| -> NativeRustSdkImportResult<i64> {{"
    assert src.count(start) == 1
    pos = src.index(start) + len(start)
    end = src.index(failure, pos)
    assert src[pos:end].split() == " ".join(reads).split()
    src = src[:end] + f"NativeRustSdkImportResult::Success({result})" + src[end + len(failure):]
Path("consumer/src/edited.rs").write_text(src)
PY

cat > consumer/src/main.rs <<'RS'
#![forbid(unsafe_code)]
mod blank;
mod edited;
use semaprax_generated_native_rust_sdk::{
    callback_args::{spx_left_dot_read as left, spx_right_dot_read as right},
    remaining_crossings, NativeRustSdk, NativeRustSdkAdmissionError, NativeRustSdkCallError,
    NativeRustSdkImportResult::{HostFailure, Success},
    QualifiedCallbacks, QualifiedFunctions,
};

fn main() {
    let mut blank = NativeRustSdk::new(blank::callbacks(), &["host.math"]).unwrap();
    assert_eq!(blank.apply(50, 9), Err(NativeRustSdkCallError::HostFailed));
    assert_eq!(remaining_crossings(&blank), 4094);
    let mut edited = NativeRustSdk::new(edited::callbacks(), &["host.math"]).unwrap();
    assert_eq!(edited.apply(50, 9), Ok(42));
    assert_eq!(remaining_crossings(&edited), 4093);

    let functions = || QualifiedFunctions {
        spx_left_dot_read: left::bind(|args| args.left - args.right),
        spx_right_dot_read: right::bind(|_| 1),
    };
    assert!(matches!(
        NativeRustSdk::new(functions(), &[]),
        Err(NativeRustSdkAdmissionError)
    ));
    let mut sdk = NativeRustSdk::new(functions(), &["host.math"]).unwrap();
    assert_eq!(sdk.apply(50, 9), Ok(42));
    assert_eq!(remaining_crossings(&sdk), 4093);

    let mut state = 0;
    {
        let host = QualifiedCallbacks {
            spx_left_dot_read: left::bind_with_state(|s: &mut i64, args| {
                *s = args.left - args.right;
                if *s < 0 { HostFailure } else { Success(*s) }
            }),
            spx_right_dot_read: right::bind_with_state(|s: &mut i64, _| {
                assert_eq!(*s, 41);
                *s += 1;
                Success(1)
            }),
        };
        let mut sdk = NativeRustSdk::new(host.with_state(&mut state), &["host.math"]).unwrap();
        assert_eq!(sdk.apply(9, 50), Err(NativeRustSdkCallError::HostFailed));
        assert_eq!(remaining_crossings(&sdk), 4094);
        assert_eq!(sdk.apply(50, 9), Ok(42));
        assert_eq!(remaining_crossings(&sdk), 4091);
    }
    assert_eq!(state, 42);
}
RS
cargo generate-lockfile --offline --manifest-path consumer/Cargo.toml
cargo run --locked --offline --manifest-path consumer/Cargo.toml
echo 'Qualified callback arguments passed admission, ordering, failure and recovery to 42'
