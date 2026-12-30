#!/usr/bin/env bash
# Exercise direct Cargo tracking, Rust imports and an intentionally stale matcher.
set -euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d "${TMPDIR:?}/spx-shared.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
export TMPDIR="$work" CARGO_TARGET_DIR="$work/target"
client=examples/calculator-rust/inline
helper=crates/semaprax-inline
mkdir -p "$work/$client/src" "$work/$helper"
cp -R "$helper"/{Cargo.toml,src} "$work/$helper/"
cp "$client"/{Cargo.toml,Cargo.lock} "$work/$client/"
# Split the existing callback example without evaluating the host.
python3 -IB - "$client" "$work/$client" <<'PY'
from pathlib import Path
import sys
src, dest = map(Path, sys.argv[1:])
host = (src / "src/main.rs").read_text()
before, rest = host.split('source r#"', 1)
module, after = rest.split('"#;', 1)
(dest / "api.spx").write_text(module)
(dest / "src/main.rs").write_text(before + "source file;" + after)
PY
cd "$work/$client"
cat > build.rs <<'RUST'
fn main() {
    semaprax_inline::build_with_module("src/main.rs", "api.spx");
}
RUST
run() { cargo run --offline --locked --quiet --jobs 1; }
run | grep -Fx 42
sed 's/twice(value) + 2/twice(value) + 3/' api.spx > changed.spx
mv changed.spx api.spx
bindings=("$CARGO_TARGET_DIR"/debug/build/semaprax-calculator-inline-*/out/semaprax_inline.rs)
[[ ${#bindings[@]} == 1 && -f ${bindings[0]} ]] || exit 1
if OUT_DIR=${bindings[0]%/*} "$RUSTC" --edition=2021 --emit=metadata src/main.rs \
    -o "$work/stale.rmeta" 2>"$work/err"; then
    echo "stale module accepted" >&2
    exit 1
fi
grep -Fq 'SPX-INLINE004 module changed' "$work/err"
echo "stale module rejected before linking"
run | grep -Fx 43
