# Reproduce the eighth Thera study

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
"$PY" -I -B "$t/workspace.py" "$@" > "$SCRATCH/workspace.json"
"$PY" -I -B "$t/workspace.py" "$@" --verify "$SCRATCH/workspace.json" > "$SCRATCH/repeat.json"
cmp "$SCRATCH/workspace.json" "$SCRATCH/repeat.json"
set -- "$@" --clang /usr/bin/clang --node "$NODE"
"$PY" -I -B "$t/compare.py" "$@" > "$SCRATCH/eighth.json"
"$PY" -I -B "$t/compare.py" "$@" --verify "$SCRATCH/eighth.json" > "$SCRATCH/paired.json"
cmp "$SCRATCH/eighth.json" "$SCRATCH/paired.json"
```

Run the [project session tests](../../../tests/cli_check_routing_v1/project_overlay_session.rs)
with the same Cargo settings and `--test cli_check_routing_v1 -- project_overlay_session --test-threads=1`.
For live LSP tests set `TMPDIR` to private scratch and export `SPX` as above.
The compiler and Python environment must be trusted.

```sh
"$PY" -I -B -m unittest discover -s scripts/editor_lsp -p 'test_pull.py' -v
"$PY" -I -B -m unittest discover -s scripts/editor_lsp -p 'test_completion*.py' -v
```

[workspace.py](workspace.py) runs each language server profile twice. SEMAPRAX runs once with normal fields and once with the compact read-only projection. In the first run
four document pulls request full reports. In the second the client returns
the IDs observed in the first. The driver requires both full answers and
IDs to match within the replay, with an explicit repair in between.
Only the four framed request and response pairs count toward the diagnostic
totals. The archived bytes include headers. Each frame is tokenized separately.
The startup, edit, shutdown and standalone reference experiments are outside
that denominator. The Thera reference fixture uses real workspace paths
in temporary storage and archives relative names and ranges.

[resident.py](resident.py) compares independent checks and a single
session. The per-request model counts the command line once per process
and the JSON lines in both directions. The stale control varies the base
of a fresh invocation and the expected accepted revision of a live one.
Review the [study](../../../docs/THERA-WORKSPACE-REVIEW.md) for what the
compiler work counters include.

## Offline evidence

Use the pinned Python environment, tokenizer cache and `t` above. No compiler
or Thera installation is required for these assertions.

```sh
"$PY" -I -B -m unittest discover -s "$t" -p test_workspace.py -v
```

[The workspace receipt](workspace.json) and [paired execution receipt](eighth.json)
pin their programs and local tool hashes. Changing the toolchain may change
a live receipt. Generate a new pair in scratch for same-build repeatability.
The offline tests retain the reviewed archive identities.
