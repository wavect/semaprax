# Reproduce the fifth Thera study

Use the trusted local Thera checkout, frontend, interpreter and Python
environment in the [original comparison](README.md). Use the private
target directory, offline dependencies and single-job build settings in
the [fourth study](FEEDBACK.md). Set the absolute paths there before
running the commands below. Each driver invokes local programs with the
operator's permissions. Run one command at a time.

## Live replay

```sh
env MallocNanoZone=0 MallocSpaceEfficient=1 cargo test --config profile.test.package.semaprax.codegen-units=128 -j 1 --offline --locked -p semaprax --test projections -- editor_buffer::hints:: editor_buffer::sketch_edits:: --nocapture --test-threads=1
export SPX="$CARGO_TARGET_DIR/debug/semaprax"
t=benchmarks/cross-language-v1/thera
set -- --compiler "$SPX" --scratch "$SCRATCH" --thera "$TH" --frontend "$fe"
"$PY" -I -B "$t/repairs.py" "$@" > "$SCRATCH/repairs.json"
"$PY" -I -B "$t/repairs.py" "$@" --verify "$SCRATCH/repairs.json" > "$SCRATCH/repeat.json"
cmp "$SCRATCH/repairs.json" "$SCRATCH/repeat.json"
set -- "$@" --clang /usr/bin/clang --node "$NODE"
"$PY" -I -B "$t/compare.py" "$@" > "$SCRATCH/fifth.json"
"$PY" -I -B "$t/compare.py" "$@" --verify "$SCRATCH/fifth.json" > "$SCRATCH/paired.json"
cmp "$SCRATCH/fifth.json" "$SCRATCH/paired.json"
```

The [repair driver](repairs.py) first repeats the [previous experiment](feedback.py)
and compares the replies and costs to its archived baseline. It then
checks the compact diagnostics against the full report and applies the
proposed edits in memory. It requires the repaired bytes to equal the
original clean batch and invokes the compiler again. Both new modes
must also produce empty rows for good input. The guide probes use
Thera's supported `check --fatal-warnings guide.thera` and SEMAPRAX's
`check guide.md --examples --run --json`. Each driver binds its inputs
and tools. Compare each build with its own local repeat because tool
digests can change between builds.

## Inspect the archives offline

The [tests](test_repairs.py) reconstruct each typo and reply from the
known good sources and the previous diagnostics. They independently
encode each message, check stale input rejection and compare the
[guide and repair observations](repairs.json) with the tool digests
in the [execution archive](fifth.json). Use the cached encodings and
Python 3.13 environment in the first study.

```sh
"$PY" -I -B -m unittest discover -s "$t" -p test_repairs.py -v
"$PY" -I -B -m unittest discover -s "$t" -p test_feedback.py -v
```

See the [study](../../../docs/THERA-REPAIRS-REVIEW.md) for what the
text counts and documentation checks can establish.
