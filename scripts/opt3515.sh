#!/usr/bin/env bash
# Replay the safe caller and bridge in one clean Cargo target. Set TMPDIR to SSD scratch.
set -euo pipefail

for name in SEMAPRAX_INLINE_BUILDER CLANG RUSTC SEMAPRAX_ARCHIVER; do
    path=${!name:-}
    if [[ $path != /* || ! -f $path || ! -x $path ]]; then
        echo "Set $name to an absolute executable path." >&2
        exit 2
    fi
done
if [[ ${TMPDIR:-} != /* || ! -d $TMPDIR ]]; then
    echo 'Set TMPDIR to an absolute scratch directory.' >&2
    exit 2
fi

cd "$(dirname "$0")/.."
scratch=$(mktemp -d "$TMPDIR/opt3515.XXXXXXXX")
trap 'rm -rf "$scratch"' EXIT
export TMPDIR="$scratch" CARGO_TARGET_DIR="$scratch/target"
example=examples/calculator-rust/inline-safe
helper=crates/semaprax-inline
mkdir -p "$scratch/$example/src" "$scratch/$example/bridge/src" "$scratch/$helper"
cp "$example"/{Cargo.lock,Cargo.toml} "$scratch/$example/"
cp "$example/bridge"/{Cargo.toml,build.rs} "$scratch/$example/bridge/"
cp "$example/bridge/src/lib.rs" "$scratch/$example/bridge/src/"
cp "$example/src/main.rs" "$scratch/original.rs"
cp -R "$helper"/{Cargo.toml,src} "$scratch/$helper/"
cd "$scratch/$example"

run_example() {
    cargo run --offline --locked --quiet --jobs 1
}

expect_value() {
    local actual
    actual=$(run_example)
    if [[ $actual != "$1" ]]; then
        echo "Expected $1, got '$actual'." >&2
        exit 1
    fi
    echo "inline-safe result $actual"
}

cp "$scratch/original.rs" src/main.rs
expect_value 42

# Keep the first bridge fixed while checking the caller without Cargo or linking.
deps="$CARGO_TARGET_DIR/debug/deps"
bridges=("$deps"/libmath_bridge-*.rlib)
if [[ ${#bridges[@]} != 1 || ! -f ${bridges[0]} ]]; then
    echo "Expected one math_bridge rlib in $deps." >&2
    exit 1
fi
check_caller() {
    "$RUSTC" --edition=2021 --emit=metadata "$@" src/main.rs \
        --extern "math_bridge=${bridges[0]}" -L "dependency=$deps" -o "$scratch/main.rmeta"
}

# The same module must compile under forbid, but unsafe caller code must fail.
check_caller
printf '\nunsafe fn caller_probe() {}\n' >> src/main.rs
if check_caller --error-format=json 2>"$scratch/unsafe.err" ||
    ! grep -Fq '"code":"unsafe_code"' "$scratch/unsafe.err" ||
    ! grep -Fq 'forbid(unsafe_code)' "$scratch/unsafe.err"; then
    echo 'Expected the caller to forbid unsafe code.' >&2
    cat "$scratch/unsafe.err" >&2
    exit 1
fi
echo 'unsafe caller rejected by forbid(unsafe_code)'

sed 's/twice(value) + 2/twice(value) + 3/' "$scratch/original.rs" > src/main.rs
if check_caller 2>"$scratch/stale.err" || ! grep -Fq SPX-INLINE004 "$scratch/stale.err"; then
    echo 'Expected SPX-INLINE004 for a stale bridge matcher.' >&2
    cat "$scratch/stale.err" >&2
    exit 1
fi
echo 'stale matcher rejected (SPX-INLINE004)'
expect_value 43

sed 's/capabilities \["host\.math"\];/capabilities [];/' "$scratch/original.rs" > src/main.rs
if run_example >"$scratch/out" 2>"$scratch/err" || ! grep -Fq SPX-INLINE003 "$scratch/err"; then
    echo 'Expected SPX-INLINE003 for missing host.math.' >&2
    cat "$scratch/out" "$scratch/err" >&2
    exit 1
fi
echo 'missing host.math rejected (SPX-INLINE003)'
cp "$scratch/original.rs" src/main.rs
expect_value 42
