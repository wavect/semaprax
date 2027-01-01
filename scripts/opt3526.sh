#!/usr/bin/env bash
# Replay the inline functions and bridge in one clean Cargo target. Set TMPDIR to SSD scratch.
set -euo pipefail

if [[ (${1:-} == --starter-only || ${1:-} == --callback-starter-only) &&
      $# == 2 && $2 == /* && -x $2 && -f $2 ]]; then
    starter=$2
elif (( $# > 1 )) || [[ $# == 1 && $1 != --status-only && $1 != --contracts-only && $1 != --locals-only && $1 != --unit-only && $1 != --branches-only && $1 != --bound-only && $1 != --closures-only && $1 != --state-only && $1 != --private-only && $1 != --owned-only && $1 != --utf8-only && $1 != --word-only && $1 != --shift-only && $1 != --dispatch-only && $1 != --proved-only && $1 != --guarded-only && $1 != --computed-only && $1 != --ranges-only && $1 != --match-local-only && $1 != --tails-only && $1 != --extrema-only && $1 != --predicates-only && $1 != --membership-only && $1 != --operand-only && $1 != --retry-only ]]; then
    echo "Usage: bash scripts/opt3526.sh [--status-only|--contracts-only|--locals-only|--unit-only|--branches-only|--bound-only|--closures-only|--state-only|--private-only|--owned-only|--utf8-only|--word-only|--shift-only|--dispatch-only|--proved-only|--guarded-only|--computed-only|--ranges-only|--match-local-only|--tails-only|--extrema-only|--predicates-only|--membership-only|--operand-only|--retry-only|--starter-only /path/to/semaprax-inline|--callback-starter-only /path/to/semaprax-inline]" >&2
    exit 2
fi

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
scratch=$(mktemp -d "$TMPDIR/opt3526.XXXXXXXX")
trap 'rm -rf "$scratch"' EXIT
export TMPDIR="$scratch" CARGO_TARGET_DIR="$scratch/target"
example=examples/calculator-rust/inline-functions
helper=crates/semaprax-inline
if [[ ${1:-} == --callback-starter-only ]]; then
    bound="$example/bound.rs"
    example="new callbacks"
    "$starter" new "$scratch/$example" --helper "$PWD/$helper" --callbacks
    cp "$scratch/$example/src/main.rs" "$scratch/bound.rs"
    cmp "$bound" "$scratch/bound.rs"
    "$starter" preview --rust-api < "$scratch/bound.rs" > "$scratch/api"
    "$starter" preview --bindings < "$scratch/bound.rs" > "$scratch/bindings"
    grep -Fq 'export math.apply ' "$scratch/api"
    grep -Fq 'crate::host::double' "$scratch/bindings"
    grep -Fq 'crate::host::record' "$scratch/bindings"
    echo "inline-bound API and both callback paths verified"
elif [[ ${1:-} == --starter-only ]]; then
    example="new calculator"
    "$starter" new "$scratch/$example" --helper "$PWD/$helper"
    cp "$scratch/$example/src/main.rs" "$scratch/original.rs"
else
    mkdir -p "$scratch/$example/src" "$scratch/$example/bridge/src" "$scratch/$helper"
    cp "$example"/{Cargo.lock,Cargo.toml} "$scratch/$example/"
    cp "$example/bridge"/{Cargo.toml,build.rs} "$scratch/$example/bridge/"
    cp "$example/bridge/src/lib.rs" "$scratch/$example/bridge/src/"
    cp "$example/src/main.rs" "$scratch/original.rs"
    cp "$example"/{callback.rs,status.rs,contracts.rs,locals.rs,unit.rs,branches.rs,bound.rs,closures.rs,state.rs,private.rs,owned.rs,utf8.rs,word.rs,shift.rs,shift-errors.rs,dispatch.rs,proved.rs,guarded.rs,computed.rs,lowbits.rs,ranges.rs,match-local.rs,match-reuse.rs,tails.rs,extrema.rs,extrema-errors.rs,predicates.rs,membership.rs,operand.rs,operand-callback.rs,retry.rs} "$scratch/"
    cp -R "$helper"/{Cargo.toml,src} "$scratch/$helper/"
fi
cd "$scratch/$example"

replay_caller() {
    local name=$1 source=$2 edit=$3 actual deps bridges
    cp "$source" src/main.rs
    actual=$(cargo run --offline --locked --quiet --jobs 1)
    if [[ $actual != 42 ]]; then
        echo "Expected 42, got '$actual'." >&2
        exit 1
    fi
    echo "$name result $actual"

    # Check the edited declaration against this bridge without invoking Cargo again.
    deps="$CARGO_TARGET_DIR/debug/deps"
    bridges=("$deps"/libmath_bridge-*.rlib)
    if [[ ${#bridges[@]} != 1 || ! -f ${bridges[0]} ]]; then
        echo "Expected one math_bridge rlib in $deps." >&2
        exit 1
    fi
    sed "$edit" "$source" > src/main.rs
    if "$RUSTC" --edition=2021 --emit=metadata src/main.rs \
        --extern "math_bridge=${bridges[0]}" -L "dependency=$deps" \
        -o "$scratch/stale.rmeta" 2>"$scratch/stale.err" ||
        ! grep -Fq SPX-INLINE004 "$scratch/stale.err"; then
        echo "Expected SPX-INLINE004 for a stale $name bridge matcher." >&2
        cat "$scratch/stale.err" >&2
        exit 1
    fi
    echo "$name stale matcher rejected (SPX-INLINE004)"

    if [[ $name == inline-bound || $name == inline-closures ]]; then
        # Keep the invocation unchanged. A closure must still return unit
        # when its Rust callee changes, just as a path must match the import.
        if [[ $name == inline-closures ]]; then
            sed -e 's/fn record(value: i64) {/fn record(value: i64) -> bool {/' \
                -e 's/push(value);/push(value); true/' "$source" > src/main.rs
        else
            sed 's/fn record(value: i64)/fn record(value: i64, _: bool)/' "$source" > src/main.rs
        fi
        if "$RUSTC" --edition=2021 --emit=metadata src/main.rs \
            --extern "math_bridge=${bridges[0]}" -L "dependency=$deps" \
            -o "$scratch/signature.rmeta" 2>"$scratch/signature.err" ||
            grep -Fq SPX-INLINE004 "$scratch/signature.err" ||
            ! grep -Eq 'error\[E(0308|0593|0061)\]' "$scratch/signature.err"; then
            echo "Expected rustc to reject the bound function signature." >&2
            cat "$scratch/signature.err" >&2
            exit 1
        fi
        echo "$name incompatible Rust signature rejected"
    elif [[ $name == inline-state ]]; then
        # Both negative callers use the original macro input and bridge.
        local probe code
        for probe in receiver borrow; do
            if [[ $probe == receiver ]]; then
                # Taking ownership is incompatible with a borrowed callback.
                sed 's/fn twice(&mut self,/fn twice(mut self,/' "$source" > src/main.rs
                code='E(0308|0631)'
            else
                sed 's/sdk.apply(20)?/host.events.push(99); sdk.apply(20)?/' "$source" > src/main.rs
                code=E0499
            fi
            if "$RUSTC" --edition=2021 --emit=metadata src/main.rs \
                --extern "math_bridge=${bridges[0]}" -L "dependency=$deps" \
                -o "$scratch/$probe.rmeta" 2>"$scratch/$probe.err" ||
                grep -Fq SPX-INLINE004 "$scratch/$probe.err" ||
                ! grep -Eq "error\[$code\]" "$scratch/$probe.err"; then
                echo "Expected rustc to reject the state $probe probe with $code." >&2
                cat "$scratch/$probe.err" >&2
                exit 1
            fi
            echo "$name $probe rejected"
        done
    elif [[ $name == inline-owned ]]; then
        # The macro input stays identical. Check each constraint independently
        # so a single E0277 cannot hide a missing thread-safety boundary.
        local probe code needle
        for probe in Send Sync measure; do
            cp "$source" src/main.rs
            if [[ $probe == measure ]]; then
                code=E0599
                needle='session.measure("x")'
                echo 'fn probe(session: &mut packet::Session) { let _ = session.measure("x"); }' >> src/main.rs
            else
                code=E0277
                needle='require::<packet::Session>()'
                echo "fn probe() { fn require<T: $probe>() {} require::<packet::Session>(); }" >> src/main.rs
            fi
            if "$RUSTC" --edition=2021 --emit=metadata src/main.rs \
                --extern "math_bridge=${bridges[0]}" -L "dependency=$deps" \
                -o "$scratch/$probe.rmeta" 2>"$scratch/$probe.err" ||
                grep -Fq SPX-INLINE004 "$scratch/$probe.err" ||
                ! grep -Fq "error[$code]" "$scratch/$probe.err" ||
                ! grep -Fq "$needle" "$scratch/$probe.err"; then
                echo "Expected rustc to reject the Session $probe probe with $code." >&2
                cat "$scratch/$probe.err" >&2
                exit 1
            fi
            echo "$name Session $probe rejected ($code)"
        done
    elif [[ $name == inline-private ]]; then
        # Restore the exact declaration and change only the Rust call site.
        sed 's/math::apply(20)/math::double(20)/' "$source" > src/main.rs
        if "$RUSTC" --edition=2021 --emit=metadata src/main.rs \
            --extern "math_bridge=${bridges[0]}" -L "dependency=$deps" \
            -o "$scratch/private.rmeta" 2>"$scratch/private.err" ||
            grep -Fq SPX-INLINE004 "$scratch/private.err" ||
            ! grep -Fq 'error[E0425]' "$scratch/private.err" ||
            ! grep -Fq 'math::double(20)' "$scratch/private.err"; then
            echo "Expected rustc to reject the private helper call with E0425." >&2
            cat "$scratch/private.err" >&2
            exit 1
        fi
        echo "$name private helper unavailable to Rust (E0425)"
    fi
}

if [[ ${1:-} == --starter-only ]]; then
    replay_caller inline-starter "$scratch/original.rs" 's/n > 0/n >= 0/'
elif [[ $# == 0 ]]; then
    replay_caller inline-functions "$scratch/original.rs" 's/n > 0/n >= 0/'
    replay_caller inline-callback "$scratch/callback.rs" 's/failure infallible;/failure status "host.math.v1";/'
fi
if [[ $# == 0 || $1 == --status-only ]]; then
    # Keep the Rust signature identical and change only the declared status domain.
    replay_caller inline-status "$scratch/status.rs" 's/failure status "host\.math\.v1";/failure status "host.math.v2";/'
fi
if [[ $# == 0 || $1 == --contracts-only ]]; then
    # Change only the postcondition. The old bridge must reject the new promise.
    replay_caller inline-contracts "$scratch/contracts.rs" 's/ensures (result > 0)/ensures (result >= 0)/'
fi
if [[ $# == 0 || $1 == --locals-only ]]; then
    # Change just one initializer while keeping every signature and use identical.
    replay_caller inline-locals "$scratch/locals.rs" 's/let adjusted = doubled + 2;/let adjusted = doubled + 3;/'
fi
if [[ $# == 0 || $1 == --unit-only ]]; then
    # Change only the argument sent to the second callback.
    replay_caller inline-unit "$scratch/unit.rs" 's/notify(value);/notify(value + 1);/'
fi
if [[ $# == 0 || $1 == --branches-only ]]; then
    # Change only the argument in the nested branch.
    replay_caller inline-branches "$scratch/branches.rs" 's/notify(adjusted);/notify(value);/'
fi
if [[ $# == 0 || $1 == --bound-only || $1 == --callback-starter-only ]]; then
    replay_caller inline-bound "$scratch/bound.rs" 's/bind crate::host::record;/bind crate::host::other;/'
fi
if [[ $# == 0 || $1 == --closures-only ]]; then
    # Change only Rust arithmetic inside the fallible closure.
    replay_caller inline-closures "$scratch/closures.rs" 's/checked_mul(2)/checked_mul(3)/'
fi
if [[ $# == 0 || $1 == --state-only ]]; then
    replay_caller inline-state "$scratch/state.rs" 's/state crate::Host;/state crate::OtherHost;/'
fi
if [[ $# == 0 || $1 == --private-only ]]; then
    replay_caller inline-private "$scratch/private.rs" 's/private fn double/fn double/'
fi
if [[ $# == 0 || $1 == --owned-only ]]; then
    # Change only the private helper body, leaving the public signatures intact.
    replay_caller inline-owned "$scratch/owned.rs" 's/str_len_bytes(text)/str_len_bytes(text) + 1/'
fi
if [[ $# == 0 || $1 == --utf8-only ]]; then
    # Change only a character of the private literal.
    replay_caller inline-utf8 "$scratch/utf8.rs" '/private fn label/s/ready/READY/'
fi
if [[ $# == 0 || $1 == --word-only ]]; then
    replay_caller inline-word "$scratch/word.rs" 's/x | y/x ^ y/'
fi

if [[ $# == 0 || $1 == --shift-only ]]; then
    replay_caller inline-shift "$scratch/shift.rs" 's/value >> count/value << count/'
    replay_caller inline-shift-errors "$scratch/shift-errors.rs" 's/value >> count/value << count/'
fi

if [[ $# == 0 || $1 == --dispatch-only ]]; then
    # Change only a selected arm's callback argument in the macro input.
    replay_caller inline-dispatch "$scratch/dispatch.rs" 's/record(0); 42/record(1); 42/'
fi

if [[ $# == 0 || $1 == --proved-only ]]; then
    # Change one match arm while retaining the already-built matcher.
    replay_caller inline-proved "$scratch/proved.rs" 's/enabled => 42/enabled => 41/'
fi

if [[ $# == 0 || $1 == --guarded-only ]]; then
    # Change the guard while retaining the already-built matcher.
    replay_caller inline-guarded "$scratch/guarded.rs" 's/if allow(tag)/if !allow(tag)/'
fi

if [[ $# == 0 || $1 == --computed-only ]]; then
    # Change only the selector expression against the existing matcher.
    replay_caller inline-computed "$scratch/computed.rs" 's/match select(value) + 1/match select(value) + 2/'
    replay_caller inline-lowbits "$scratch/lowbits.rs" 's/match value & 3/match value \& 1/'
fi

if [[ $# == 0 || $1 == --ranges-only ]]; then
    replay_caller inline-ranges "$scratch/ranges.rs" 's/304\.\.=305/304..=306/'
fi

if [[ $# == 0 || $1 == --match-local-only ]]; then
    replay_caller inline-match-local "$scratch/match-local.rs" 's/match select(value) + 1/match select(value) + 2/'
    replay_caller inline-match-reuse "$scratch/match-reuse.rs" 's/1 => 7/1 => 8/'
fi

if [[ $# == 0 || $1 == --tails-only ]]; then
    replay_caller inline-tails "$scratch/tails.rs" 's/\.\.=0 if enabled/..0 if enabled/'
fi

if [[ $# == 0 || $1 == --predicates-only ]]; then
    replay_caller inline-predicates "$scratch/predicates.rs" 's/0\.\.=9 if enabled/0..=8 if enabled/'
fi

if [[ $# == 0 || $1 == --extrema-only ]]; then
    replay_caller inline-extrema "$scratch/extrema.rs" 's/sample.min(42)/sample.min(41)/'
    replay_caller inline-extrema-errors "$scratch/extrema-errors.rs" 's/y + 1/y + 2/'
fi

if [[ $# == 0 || $1 == --membership-only ]]; then
    replay_caller inline-membership "$scratch/membership.rs" 's/200\.\.=299/200..=298/'
fi

if [[ $# == 0 || $1 == --operand-only ]]; then
    replay_caller inline-operand "$scratch/operand.rs" 's/200\.\.=299/200..=298/'
    replay_caller inline-operand-callback "$scratch/operand-callback.rs" 's/0 | 1 if allow(value)/0 | 2 if allow(value)/'
fi

if [[ $# == 0 || $1 == --retry-only ]]; then
    replay_caller inline-retry "$scratch/retry.rs" 's/500\.\.=599/500..=598/'
fi
