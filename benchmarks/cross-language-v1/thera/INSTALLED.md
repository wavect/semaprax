# Replay the installed compiler study

Use the trusted Darwin arm64 host, absolute paths and cached encodings
in the [first comparison](README.md). Keep `PY`, `t`, `TH`, `NODE`,
`SCRATCH` and `fe` as defined there. The same pinned Thera runtime and
self-compiled frontend are used here. Every live run launches trusted
tools with the operator's permissions. Use an empty, private scratch
directory outside either source tree. Run commands separately.

The second study used a fresh test-profile CLI from the isolated checkout
with Rust debug information and incremental compilation disabled. It
measures request size and output, without drawing speed conclusions.
Set `CARGO_TARGET_DIR` to a private absolute path under this checkout's
`target` directory. With dependencies already cached, a focused build
that also exercises the installed creation route is

```sh
export CARGO_BUILD_JOBS=1 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0
cargo test --locked --offline -p semaprax --test projections -- editor_buffer_create --test-threads=1
export SPX="$CARGO_TARGET_DIR/debug/semaprax"
```

## Local replay

```sh
set -- --compiler "$SPX" --scratch "$SCRATCH"
"$PY" -I -B "$t/installed.py" "$@" > "$SCRATCH/installed.json"
"$PY" -I -B "$t/installed.py" "$@" --verify "$SCRATCH/installed.json" > "$SCRATCH/installed2.json"
cmp "$SCRATCH/installed.json" "$SCRATCH/installed2.json"
"$PY" -I -B scripts/guide_examples/oracle.py "$@" --all > "$SCRATCH/guide.json"
"$PY" -I -B scripts/guide_examples/oracle.py "$@" --all --verify "$SCRATCH/guide.json" > "$SCRATCH/guide2.json"
cmp "$SCRATCH/guide.json" "$SCRATCH/guide2.json"
set -- "$@" --thera "$TH" --frontend "$fe"
"$PY" -I -B "$t/compact.py" "$@" > "$SCRATCH/compact.json"
"$PY" -I -B "$t/compact.py" "$@" --verify "$SCRATCH/compact.json" > "$SCRATCH/compact2.json"
cmp "$SCRATCH/compact.json" "$SCRATCH/compact2.json"
set -- "$@" --clang /usr/bin/clang --node "$NODE"
"$PY" -I -B "$t/compare.py" "$@" > "$SCRATCH/integrated.json"
"$PY" -I -B "$t/compare.py" "$@" --verify "$SCRATCH/integrated.json" > "$SCRATCH/integrated2.json"
cmp "$SCRATCH/integrated.json" "$SCRATCH/integrated2.json"
```

The [installed study](installed.py) checks stdout against each complete
source fixture, follows every returned ID, and validates four real JSON
diagnostics and one corrected source. Its request measure is one LF-terminated
command plus stdin when applicable. File-based diagnostic probes count
source separately. The [whitespace control](compact.py) uses a restricted
rewrite on this exact corpus. It executes each compact Thera input, invokes
the upstream formatter, and compares bytes. It verifies the complete
SEMAPRAX expansion against the same targets as the [paired runner](compare.py).
The [guide oracle](../../../scripts/guide_examples/ORACLE.md) checks each
selected example against an independently specified value.

## Archived results

Read the [analysis](../../../docs/THERA-INTEGRATED-REVIEW.md) with the
[installed](installed.json), [compact](compact.json), [guide](guide.json)
and [paired](integrated.json) observations. Tool digests are part of these
receipts. A different toolchain can reproduce outcomes with different
digests. Verify a fresh run against its own repeat. The following offline
checks need the cached encoders but neither executable.

```sh
"$PY" -I -B "$t/verify_archive.py"
"$PY" -I -B -m unittest discover -s "$t" -p test_installed.py -v
```
