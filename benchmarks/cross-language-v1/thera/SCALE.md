# Reproduce the tenth Thera study

Use the trusted local tools and scratch directory from the
[original comparison](README.md) and the private offline compiler
build settings from the [fourth study](FEEDBACK.md). These programs
run with the operator's permissions. Run one command at a time.
The archive used the debug compiler from the focused integration build.

```sh
env MallocNanoZone=0 MallocSpaceEfficient=1 cargo test --config profile.test.package.semaprax.codegen-units=128 -j 1 --offline --locked -p semaprax --test cli_check_routing_v1 -- editor_ --nocapture --test-threads=1
export SPX="$CARGO_TARGET_DIR/debug/semaprax"
t=benchmarks/cross-language-v1/thera
set -- --compiler "$SPX" --scratch "$SCRATCH" --thera "$TH" --frontend "$fe"
"$PY" -I -B "$t/scale.py" "$@" --timings > "$SCRATCH/scale.json"
"$PY" -I -B "$t/scale.py" "$@" --timings --verify "$SCRATCH/scale.json" > "$SCRATCH/repeat.json"
cmp "$SCRATCH/scale.json" "$SCRATCH/repeat.json"
set -- "$@" --clang /usr/bin/clang --node "$NODE"
"$PY" -I -B "$t/compare.py" "$@" > "$SCRATCH/tenth.json"
"$PY" -I -B "$t/compare.py" "$@" --verify "$SCRATCH/tenth.json" > "$SCRATCH/paired.json"
cmp "$SCRATCH/tenth.json" "$SCRATCH/paired.json"
```

The [driver](scale.py) replays the [previous study](DISCOVERY.md),
then tests [rename and collision handling](scale_rename.py) in two
fresh directories. It checks every changed identifier against the
fixture and replays edits as unsaved buffers. It never writes a rename
to the fixture files. The two providers have a second function named
`subtract`, and each project includes an unrelated `add`.

For each lookup trial the driver launches a fresh SEMAPRAX language
server, initializes it and asks for `calculator.add` with every file
closed. It repeats that query 16 times. One-shot checking runs first,
then resident checking, then the pair repeats on a larger fixture.
An identical parsed result is required within a session. Across
sessions the driver compares parsed values after normalizing the
temporary URI. No warmup samples are discarded. `--timings` writes
wall-clock milliseconds to stderr. Machine load, file caching and
run order can influence these measurements. Elapsed time never enters
a digest or serves as a passing threshold.

The [scale archive](scale.json) and [paired observations](tenth.json)
pin exact tool builds. An independently built binary can have a different
digest. Verify a fresh run against its own repeat. To check the committed
evidence offline using the prepared Python environment, run

```sh
"$PY" -I -B -m unittest discover -s "$t" -p test_scale.py -v
```

The [analysis](../../../docs/THERA-SCALE-REVIEW.md) describes the
scope of these observations.
