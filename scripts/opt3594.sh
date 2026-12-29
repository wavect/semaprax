#!/usr/bin/env bash
# Replay the public library starter with a separate Rust binary in one private target.
set -euo pipefail

if [[ $# != 1 || $1 != /* || ! -f $1 || ! -x $1 ]]; then
    echo "Usage: bash scripts/opt3594.sh /absolute/path/to/semaprax-inline" >&2
    exit 2
fi
starter=$1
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
helper="$PWD/crates/semaprax-inline"
scratch=$(mktemp -d "$TMPDIR/opt3594.XXXXXXXX")
trap 'rm -rf "$scratch"' EXIT
export TMPDIR="$scratch" CARGO_TARGET_DIR="$scratch/target" CARGO_BUILD_JOBS=1
package=semaprax-calculator-inline-functions
project="$scratch/public library"
"$starter" new "$project" --helper "$helper" --library
cd "$project"

# Run the generated downstream caller unchanged, including its grant checks.
grep -Fq 'math::connect(&[])' src/main.rs
grep -Fq 'math::NativeRustSdkAdmissionError' src/main.rs
grep -Fq 'math::connect(&["host.math"])' src/main.rs
grep -Fq 'sdk.apply(20)?' src/main.rs
"$starter" preview --source < src/lib.rs > "$scratch/public.spx"
grep -Fq 'fn add_two(' "$scratch/public.spx"
actual=$(cargo run --bin "$package" --offline --locked --quiet --jobs 1)
if [[ $actual != 42 ]]; then
    echo "Expected the library caller to print 42." >&2
    exit 1
fi

# Use the exact artifacts that just ran. These probes cannot trigger a rebuild.
deps="$CARGO_TARGET_DIR/debug/deps"
bridges=("$deps"/libmath_bridge-*.rlib)
libraries=("$deps"/libsemaprax_calculator_inline_functions-*.rlib)
if [[ ${#bridges[@]} != 1 || ! -f ${bridges[0]} || ${#libraries[@]} != 1 || ! -f ${libraries[0]} ]]; then
    echo "Expected one bridge and one consumer library." >&2
    exit 1
fi
reject_probe() {
    local probe=$1 code=$2 needle=$3
    shift 3
    local log="$scratch/$probe.err"
    if "$RUSTC" --edition=2021 --emit=metadata "$scratch/$probe.rs" -L "dependency=$deps" \
        "$@" -o "$scratch/$probe.rmeta" 2>"$log" ||
        ! grep -Fq "$code" "$log" || ! grep -Fq "$needle" "$log" ||
        { [[ $probe != stale ]] && grep -Fq SPX-INLINE004 "$log"; }; then
        echo "Expected $code for $probe." >&2
        cat "$log" >&2
        exit 1
    fi
}
sed 's/pub mod math;/mod math;/' src/lib.rs > "$scratch/stale.rs"
reject_probe stale SPX-INLINE004 'semaprax!' --crate-type=lib --extern "math_bridge=${bridges[0]}"
sed 's/sdk.apply(20)/sdk.add_two(20)/' src/main.rs > "$scratch/private_helper.rs"
reject_probe private_helper 'error[E0599]' 'sdk.add_two(20)' \
    --extern "semaprax_calculator_inline_functions=${libraries[0]}"
echo "Public library returned 42. Stale visibility and private helper call refused."

# Fresh projects force Cargo to generate matching bridges for each visibility.
# Both libraries must compile before their unchanged binary imports are denied.
for visibility in crate private; do
    variant="$scratch/$visibility"
    "$starter" new "$variant" --helper "$helper" --library
    declaration='mod math;'
    if [[ $visibility == crate ]]; then declaration='pub(crate) mod math;'; fi
    sed "s/pub mod math;/$declaration/" src/lib.rs > "$variant/src/lib.rs"
    if [[ $visibility == crate ]]; then
        # A private module cannot be re-exported at crate visibility (E0365).
        echo 'pub(crate) use math as shared_math;' >> "$variant/src/lib.rs"
    fi
    cmp src/main.rs "$variant/src/main.rs"
    "$starter" preview --source < "$variant/src/lib.rs" > "$scratch/$visibility.spx"
    cmp "$scratch/public.spx" "$scratch/$visibility.spx"
    log="$scratch/$visibility.err"
    if cargo check --manifest-path "$variant/Cargo.toml" --bin "$package" \
        --offline --locked --jobs 1 --quiet 2>"$log" ||
        grep -Fq SPX-INLINE004 "$log" || ! grep -Fq 'error[E0603]' "$log" ||
        ! grep -Fq 'semaprax_calculator_inline_functions::math' "$log"; then
        echo "Expected E0603 importing $declaration from the binary." >&2
        cat "$log" >&2
        exit 1
    fi
    echo "$visibility library has identical SEMAPRAX source and denies downstream access (E0603)."
done
