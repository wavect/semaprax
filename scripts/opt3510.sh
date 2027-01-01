#!/usr/bin/env bash
# Replay the inline example in one clean Cargo target. Set TMPDIR to SSD scratch.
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
scratch=$(mktemp -d "$TMPDIR/opt3510.XXXXXXXX")
trap 'rm -rf "$scratch"' EXIT
export TMPDIR="$scratch" CARGO_TARGET_DIR="$scratch/target"
example=examples/calculator-rust/inline
helper=crates/semaprax-inline
mkdir -p "$scratch/$example/src" "$scratch/$helper"
cp "$example"/{Cargo.lock,Cargo.toml,build.rs} "$scratch/$example/"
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
    echo "inline result $actual"
}

expect_rejection() {
    if run_example >"$scratch/out" 2>"$scratch/err" || ! grep -Fq SPX-INLINE003 "$scratch/err"; then
        echo "Expected SPX-INLINE003 for $1." >&2
        cat "$scratch/out" "$scratch/err" >&2
        exit 1
    fi
    echo "$1 rejected (SPX-INLINE003)"
}

# Each change starts from the valid declaration so failures are independent.
cp "$scratch/original.rs" src/main.rs
expect_value 42
sed 's/twice(value) + 2/twice(value) + 3/' "$scratch/original.rs" > src/main.rs
# Compile the edited caller against the old matcher without invoking Cargo.
# The stale declaration must fail before rustc can link the original archive.
bindings=("$CARGO_TARGET_DIR"/debug/build/semaprax-calculator-inline-*/out/semaprax_inline.rs)
[[ ${#bindings[@]} == 1 && -f ${bindings[0]} ]]
if OUT_DIR=${bindings[0]%/*} "$RUSTC" --edition=2021 --emit=metadata src/main.rs \
    -o "$scratch/stale.rmeta" 2>"$scratch/stale.err" || ! grep -Fq SPX-INLINE004 "$scratch/stale.err"; then
    echo "Expected SPX-INLINE004 for a stale matcher." >&2
    cat "$scratch/stale.err" >&2
    exit 1
fi
echo "stale matcher rejected (SPX-INLINE004)"
expect_value 43
sed 's/twice(value) + 2/twice(value) +/' "$scratch/original.rs" > src/main.rs
expect_rejection 'malformed SPX'
grep -Fq 'src/main.rs:27:1 (SEMAPRAX 20:1) SPX-P201' "$scratch/err"
echo 'located SPX-P201 at src/main.rs:27:1'
sed 's/capabilities \["host\.math"\];/capabilities [];/' "$scratch/original.rs" > src/main.rs
expect_rejection 'missing host.math'
cp "$scratch/original.rs" src/main.rs
expect_value 42
