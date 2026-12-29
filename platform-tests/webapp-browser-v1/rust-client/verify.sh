#!/bin/sh
# Run from the repository root with an already built compiler.
set -eu
if [ "$#" -gt 1 ] || { [ "$#" -eq 1 ] && [ "$1" != --sessions-only ]; }; then
    echo "Usage: sh $0 [--sessions-only]" >&2
    exit 2
fi
: "${SEMAPRAX_BIN:?set SEMAPRAX_BIN to an absolute path}"
here=platform-tests/webapp-browser-v1
root=$(mktemp -d "${TMPDIR:-/tmp}/webapp-client.XXXXXXXX")
trap 'rm -rf "$root"' EXIT
mkdir "$root/tests"
cp "$here/tests/fixture.mjs" "$root/tests/"
cp -R "$here/rust-client" "$root/client"
project() {
    "$SEMAPRAX_BIN" webapp "$1" --rust-client >"$root/client/src/$2.rs"
    "$SEMAPRAX_BIN" webapp "$1" --api --json >"$root/$2.json"
    "$SEMAPRAX_BIN" webapp "$1" -o "$root/$2"
    node "$root/client/contract.mjs" "$root/$2" "$root/$2.json"
}
cp examples/webapp/workboard.spx "$root/workboard.spx"
# Same source and task selection, with two distinct presentation options.
pin() {
    name="$1"
    shift
    "$SEMAPRAX_BIN" webapp "$root/workboard.spx" --rust-client --entity task --pin-projection "$@" >"$root/client/src/$name.rs"
}
pin session_web --sessions
pin session_reader --sessions --read-only
export CARGO_TARGET_DIR="$root/target" TMPDIR="$root"
if [ "${1:-}" = --sessions-only ]; then
    "$SEMAPRAX_BIN" webapp "$root/workboard.spx" -o "$root/web"
    cd "$root/client"
    cargo build --offline --locked --jobs 1 --bin session_client
    node sessions.mjs "$root/web" "$CARGO_TARGET_DIR/debug/session_client"
    exit 0
fi
project "$root/workboard.spx" web
pin pinned
pin pinned_reader --read-only
pin retitled --title "Operations board"
"$SEMAPRAX_BIN" webapp "$root/workboard.spx" --title "Operations board" -o "$root/retitled"
# A different checked action body with the very same request shape and route.
sed 's/points: points + input_amount,/points: points + (input_amount - 1),/' \
    "$root/workboard.spx" >"$root/other.spx"
"$SEMAPRAX_BIN" webapp "$root/other.spx" --rust-client --entity task >"$root/client/src/other.rs"
teamdesk=benchmarks/webapp-tokens-v2/semaprax/teamdesk.spx
project "$teamdesk" teamdesk_web
"$SEMAPRAX_BIN" webapp "$teamdesk" --rust-client --entity task >"$root/client/src/task_web.rs"
"$SEMAPRAX_BIN" webapp "$teamdesk" --rust-client --read-only --entity task >"$root/client/src/reader_web.rs"
"$SEMAPRAX_BIN" webapp "$root/workboard.spx" --rust-client --read-only >"$root/client/src/board_reader_web.rs"
"$SEMAPRAX_BIN" webapp "$root/workboard.spx" --rust-client --read-only --entity member >"$root/client/src/member_reader_web.rs"
project "$here/rust-client/edge.spx" edge_web
cp "$here/lesson.spx" "$root/lesson.spx"
"$SEMAPRAX_BIN" webapp "$root/lesson.spx" -o "$root/lesson"
"$SEMAPRAX_BIN" webapp "$root/lesson.spx" --rust-client --entity lesson >"$root/client/src/lesson_web.rs"
"$SEMAPRAX_BIN" webapp "$root/lesson.spx" --rust-client --read-only --entity topic >"$root/client/src/topic_web.rs"
"$SEMAPRAX_BIN" webapp "$here/links.spx" --rust-client --entity node >"$root/client/src/node_web.rs"
cd "$root/client"
cargo build --offline --locked --jobs 1
node sessions.mjs "$root/web" "$CARGO_TARGET_DIR/debug/session_client"
"$CARGO_TARGET_DIR/debug/page_bounds"
"$CARGO_TARGET_DIR/debug/edge"
"$CARGO_TARGET_DIR/debug/teamdesk"
"$CARGO_TARGET_DIR/debug/reader"
node labeled.mjs "$root/lesson" "$CARGO_TARGET_DIR/debug/labeled" "$root/lesson.spx"
node workboard.mjs "$root/web" "$CARGO_TARGET_DIR/debug/workboard-client" \
    "$root/workboard.spx" "$root/other.spx" "$root/retitled"
