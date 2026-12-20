# Reproduce the ninth Thera study

Use the trusted local Thera checkout, frontend, interpreter and Python
environment in the [original comparison](README.md). Use the private
target directory, offline dependencies and single-job build settings in
the [fourth study](FEEDBACK.md). Set the absolute paths there before
running the commands below. Each driver invokes local programs with the
operator's permissions. Run one command at a time.

## Live replay

```sh
env MallocNanoZone=0 MallocSpaceEfficient=1 cargo test --config profile.test.package.semaprax.codegen-units=128 -j 1 --offline --locked -p semaprax --test projections -- query_projection::references:: --nocapture --test-threads=1
export SPX="$CARGO_TARGET_DIR/debug/semaprax"
t=benchmarks/cross-language-v1/thera
set -- --compiler "$SPX" --scratch "$SCRATCH" --thera "$TH" --frontend "$fe"
"$PY" -I -B "$t/discovery.py" "$@" > "$SCRATCH/discovery.json"
"$PY" -I -B "$t/discovery.py" "$@" --verify "$SCRATCH/discovery.json" > "$SCRATCH/repeat.json"
cmp "$SCRATCH/discovery.json" "$SCRATCH/repeat.json"
set -- "$@" --clang /usr/bin/clang --node "$NODE"
"$PY" -I -B "$t/compare.py" "$@" > "$SCRATCH/ninth.json"
"$PY" -I -B "$t/compare.py" "$@" --verify "$SCRATCH/ninth.json" > "$SCRATCH/paired.json"
cmp "$SCRATCH/ninth.json" "$SCRATCH/paired.json"
```

Run the CLI checks under the same build settings with
`--test cli_check_routing_v1 -- editor_project:: --test-threads=1`,
then `--test cli_check_routing_v1 -- project_overlay_session --test-threads=1`.
For editor tests export `SPX` as above and set `TMPDIR` to private scratch.

```sh
"$PY" -I -B -m unittest discover -s scripts/editor_lsp -p 'test_project*.py' -v
```

[discovery.py](discovery.py) first reruns the [eighth driver](workspace.py).
Every observation except the tool inventory must reproduce the archived
[workspace receipt](workspace.json). The new receipt identifies the tools,
the original archive and the complete replay digest.

In separate scratch directories the two language servers open a provider
and search for a symbol shared with another declaration. Only one provider
has callers. The probe removes one closed call on disk, measures the
answer before and after a watcher notification and restores the fixture. The probe asks for those closed locations, prepares the call
hierarchy and requests diagnostics in a closed consumer before an API change,
during the break and after recovery. URI locations are checked against
original bytes and archived relative to the fixture root. This experiment
does not measure latency.

[patches.py](patches.py) checks seven original session requests and four
alternate exchanges using byte edits. Each compact response is bound to
its full LF-terminated report. All requested readbacks must match the
recorded full reports byte for byte. Costs include the command once per
session and both directions of every message, including refused edits
and all selected evidence requests.

## Offline verification

Use the pinned Python environment and both cached tokenizers from the
[original study](README.md). These tests need neither compiler.

```sh
"$PY" -I -B -m unittest discover -s "$t" -p test_workspace.py -v
"$PY" -I -B -m unittest discover -s "$t" -p test_discovery.py -v
```

The [editor archive](discovery.json) and [program archive](ninth.json)
are reviewed together. Source hashes are exact. Rebuilds can change
binary hashes. Repeat locally against one set of trusted executables.
See the [study](../../../docs/THERA-DISCOVERY-REVIEW.md) for scope.
