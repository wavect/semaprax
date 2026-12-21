# Reproduce the Intent contract comparison

The [seventh study](BURSTS.md) compares edit bursts, first response,
warmed latency and two-way token costs over real stdio connections.

The [sixth study](EDITOR.md) compares unsaved editor feedback, checked
repairs and cold protocol costs across seven live sessions.

The [fifth study](LINTING.md) compares standalone lint, checks a rename
and measures when counts hide a regression.

The [fourth study](INTERACTIONS.md) runs generated tests, counts project
results and exercises the same named cases on three local targets.

The [third study](RERUNS.md) compares test discovery and execution,
pinpoints a nested failure and checks which contracts depend on one test.

The [second study](TARGETS.md) reuses these fixtures for a comparison
across six execution paths, including inputs near the precision limit of
JavaScript numbers.

This local experiment uses trusted executables and a fresh private scratch
directory. Each tool runs with the operator's permissions. Review the
upstream checkout and [driver](study.py) first. Use a single job and run
one command at a time. The [study](../../../docs/INTENT-REVIEW.md) explains
how to interpret the observations.

## Inputs

Use a clean checkout of [Intent c8933f0](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/README.md), Go 1.26.12,
Node, Z3 and a private SEMAPRAX debug build. Use the same trusted Thera
checkout and frontend as the [tenth editor study](../thera/SCALE.md).
That dependency lets [history.py](history.py) check all previous editor
observations with the current compiler and adapter. Set `PY` to the
absolute path of a Python 3.13 environment containing tiktoken 0.12.0,
and `TIKTOKEN_CACHE_DIR` to the prepared offline vocabulary directory.

Set `INTENT` to the absolute checkout path, `GO` to the Go executable,
`SCRATCH` to private temporary storage, `NODE` and `Z3` to absolute
executables and `TH` and `fe` to the Thera checkout and frontend.
The Z3 executable must be named `z3`. Use an isolated `CARGO_TARGET_DIR`
for this checkout and pre-provision locked dependencies. The recorded
run used Darwin arm64, debug info off and incremental compilation off.

```sh
export TMPDIR="$SCRATCH" GOPATH="$SCRATCH/gopath" GOCACHE="$SCRATCH/gocache"
export GOTMPDIR="$SCRATCH" GOTOOLCHAIN=local GOPROXY=off CGO_ENABLED=0 GOMAXPROCS=2
(cd "$INTENT" && "$GO" build -p 1 -trimpath -o "$SCRATCH/intentc" ./cmd/intentc)
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0
env MallocNanoZone=0 MallocSpaceEfficient=1 cargo test --config profile.test.package.semaprax.codegen-units=128 -j 1 --offline --locked -p semaprax --test property_tests_v1 -- guided_ --test-threads=1
t=benchmarks/cross-language-v1/intent
set -- --compiler "$CARGO_TARGET_DIR/debug/semaprax" --intentc "$SCRATCH/intentc" \
  --node "$NODE" --z3 "$Z3" --upstream "$INTENT" --thera "$TH" \
  --frontend "$fe" --scratch "$SCRATCH"
"$PY" -I -B "$t/study.py" "$@" > "$SCRATCH/intent.json"
"$PY" -I -B "$t/study.py" "$@" --verify "$SCRATCH/intent.json" > "$SCRATCH/repeat.json"
cmp "$SCRATCH/intent.json" "$SCRATCH/repeat.json"
```

The checked-in [receipt](intent.json) pins the tools used for that run.
Rebuilding tools or changing a toolchain can change their digests.
The driver checks the selected upstream Git revision and executable
hashes separately. It cannot establish how a supplied binary was built.

## What runs

The driver derives five paired inputs from [step.intent](step.intent)
and [step.spx](step.spx). It compiles each Intent program to JavaScript
and runs that output in Node. It inspects the generated test loop without
executing it. It separately calls SEMAPRAX's interpreter and the default
and guided property analyzers. It verifies all full receipts, expands
each brief digest, checks a rejected stale receipt and digest, and reviews
a project containing the repaired provider. Comparisons consume JSON or
bounded local outputs. No clock values or local scratch paths enter the
archive.

For an offline check of the committed evidence and the earlier
editor observations, run

```sh
"$PY" -I -B -m unittest discover -s "$t" -p test_intent.py -v
"$PY" -I -B -m unittest discover -s "$t/../thera" -p test_scale.py -v
```
