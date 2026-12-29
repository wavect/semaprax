#!/usr/bin/env bash
# Exercise the exact and inconclusive limits on the same live scalar bridge.
# Supply the SDK CLI's usual absolute tool paths and a fresh scratch path.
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
cat > expansion.spx <<'SPX'
module expansion;
permit { host.math }
@id("host.math")
interface HostMath permits { host.math } {
    @id("host.double")
    import rust fn twice(value: i64) -> i64
        effects { host.math }
        failure infallible;
}
@id("layer.step1")
fn layer_1(n: i64) -> i64 uses { host.math } { twice(n) }
SPX
# Each additional layer doubles the number of callbacks and adds one.
for ((i=2; i<=12; i++)); do
    prev=$((i-1))
    cat >> expansion.spx <<SPX
@id("layer.step$i")
fn layer_$i(n: i64) -> i64 uses { host.math } { twice(layer_$prev(layer_$prev(n))) }
SPX
done
cat >> expansion.spx <<'SPX'
@id("over.limit")
fn over_limit(n: i64) -> i64 uses { host.math } { twice(layer_12(n)) }
@id("expansion.zero")
fn zero() -> i64 { 42 }
@id("expansion.identity")
fn identity(sdk: i64, None: i64) -> i64 { sdk - None }
@id("expansion.main")
fn main() -> i64 { 0 }
SPX
# Supply the exports in reverse ID order to catch a swapped proof.
selection=(--stdin --export over.limit --export layer.step12 --export expansion.zero --export expansion.identity --import host.double --capability host.math)
"$sdk" preview --call-plan "${selection[@]}" < expansion.spx > plan.json
"$sdk" source "${selection[@]}" --output "$root/callback-sdk" < expansion.spx > sdk.json
python3 -IB - <<'PY'
import json
from pathlib import Path
plan = json.loads(Path("plan.json").read_bytes())
assert [(row["id"], row["crossings_upper"]) for row in plan["exports"]] == [
    ("expansion.identity", 1), ("expansion.zero", 1), ("layer.step12", 4096), ("over.limit", None)
]
PY
cat > consumer/src/main.rs <<'RUST'
use semaprax_generated_native_rust_sdk::{
    batch::{self, BatchError}, batch_into, checked_callback, named, preflight::{self, PreflightError},
    remaining_crossings, Functions, NativeRustSdk,
};
use std::cell::Cell;

fn main() {
    let calls = Cell::new(0);
    let host = Functions {
        double: |value: i64| {
            calls.set(calls.get() + 1);
            value
        },
    };
    let mut sdk = NativeRustSdk::new(host, &["host.math"]).unwrap();
    // Keep sdk and the Rust pattern None as field names only.
    let mut pure = NativeRustSdk::new(Functions { double: |value| value }, &["host.math"]).unwrap();
    assert_eq!(checked_callback::zero(&mut pure)(), Ok(42));
    assert_eq!(checked_callback::identity(&mut pure)(21, 4), Ok(17));
    assert_eq!(named::identity { None: 4, sdk: 21 }.call(&mut pure), Ok(17));
    assert_eq!(remaining_crossings(&pure), 4093);
    assert_eq!(batch::limit(&mut sdk, &[]), Ok(vec![]));
    assert_eq!(batch::limit(&mut sdk, &[named::limit { n: 42 }]), Err(BatchError::Inconclusive));
    let mut output = [-1];
    let input = [named::limit { n: 42 }];
    assert_eq!(batch_into::limit(&mut sdk, &[], &mut output), Ok(()));
    assert_eq!(batch_into::limit(&mut sdk, &input, &mut []),
        Err(batch_into::BatchError::OutputTooShort { requested: 1, available: 0 }));
    assert_eq!(batch_into::spx_over_dot_limit(&mut sdk, &input, &mut output),
        Err(batch_into::BatchError::Inconclusive));
    assert_eq!(output, [-1]);
    let calls_over_budget = [named::step12 { n: 42 }, named::step12 { n: 21 }];
    assert_eq!(batch::step12(&mut sdk, &calls_over_budget),
        Err(BatchError::Insufficient { requested: 2, maximum: 1 }));
    assert_eq!(preflight::limit(&mut sdk, 42), Err(PreflightError::Inconclusive));
    assert_eq!(checked_callback::limit(&mut sdk)(42), Err(PreflightError::Inconclusive));
    assert_eq!(calls.get(), 0);
    assert_eq!(remaining_crossings(&sdk), 4096);
    assert_eq!(preflight::spx_layer_dot_step12(&mut sdk, 42), Ok(42));
    assert_eq!(calls.get(), 4095);
    assert_eq!(remaining_crossings(&sdk), 0);
    assert_eq!(batch::step12(&mut sdk, &[]), Ok(vec![]));
    assert_eq!(batch::step12(&mut sdk, &calls_over_budget[..1]),
        Err(BatchError::Insufficient { requested: 1, maximum: 0 }));
    assert_eq!(
        preflight::step12(&mut sdk, 42),
        Err(PreflightError::Insufficient { required: 4096, remaining: 0 })
    );
    assert_eq!(
        checked_callback::spx_layer_dot_step12(&mut sdk)(42),
        Err(PreflightError::Insufficient { required: 4096, remaining: 0 })
    );
    assert_eq!(calls.get(), 4095);
    assert_eq!(remaining_crossings(&sdk), 0);
}
RUST
cargo generate-lockfile --offline --manifest-path consumer/Cargo.toml
cargo run --locked --offline --manifest-path consumer/Cargo.toml
