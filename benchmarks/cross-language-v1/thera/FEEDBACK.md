# Reproduce the fourth Thera study

Use the trusted Darwin arm64 checkout, Thera runtime, self-compiled
frontend and cached Python encodings from the [first study](README.md).
Keep the absolute paths and isolated build environment from the
[installed study](INSTALLED.md). Run each command separately. The live
drivers execute trusted local tools with the operator's permissions.

```sh
export CARGO_BUILD_JOBS=1 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0
env MallocNanoZone=0 MallocSpaceEfficient=1 cargo test --config profile.test.package.semaprax.codegen-units=128 -j 1 --offline --locked -p semaprax --test projections -- editor_buffer::sketch_review:: editor_buffer::hierarchy:: --test-threads=1
export SPX="$CARGO_TARGET_DIR/debug/semaprax"
t=benchmarks/cross-language-v1/thera
set -- --compiler "$SPX" --scratch "$SCRATCH"
"$PY" -I -B "$t/lint_examples.py" "$@" > "$SCRATCH/lint_examples.json"
"$PY" -I -B "$t/lint_examples.py" "$@" --verify "$SCRATCH/lint_examples.json" > "$SCRATCH/lint_replay.json"
cmp "$SCRATCH/lint_examples.json" "$SCRATCH/lint_replay.json"
set -- "$@" --thera "$TH" --frontend "$fe"
"$PY" -I -B "$t/feedback.py" "$@" > "$SCRATCH/feedback.json"
"$PY" -I -B "$t/feedback.py" "$@" --verify "$SCRATCH/feedback.json" > "$SCRATCH/repeat.json"
cmp "$SCRATCH/feedback.json" "$SCRATCH/repeat.json"
set -- "$@" --clang /usr/bin/clang --node "$NODE"
"$PY" -I -B "$t/compare.py" "$@" > "$SCRATCH/fourth.json"
"$PY" -I -B "$t/compare.py" "$@" --verify "$SCRATCH/fourth.json" > "$SCRATCH/paired.json"
cmp "$SCRATCH/fourth.json" "$SCRATCH/paired.json"
```

The [repair driver](feedback.py) changes the last letter of each call
in the entry point to `z`. It checks each diagnostic, uses the reported
locations to reconstruct the original batch and verifies the recovered
bytes before rechecking. The [example driver](lint_examples.py) checks
copies of the direct `examples/*.spx` files individually without executing
them. The [paired runner](compare.py) exercises the unchanged canonical
fixtures. Compare each receipt with its own local repeat. Compiler and
host tool digests can differ across builds.

## Inspect the archived observations offline

Use Python 3.13, `tiktoken==0.12.0` and both cached vocabularies from
the first study. The [offline tests](test_feedback.py) reconstruct the
requests and responses, check source coordinates and costs, bind the
three archives to the same executable and compare outcomes with the
[third study](WORKFLOWS.md).

```sh
"$PY" -I -B -m unittest discover -s "$t" -p test_feedback.py -v
```

Read the [analysis](../../../docs/THERA-FEEDBACK-REVIEW.md) with the
[repair exchanges](feedback.json), [example results](lint_examples.json)
and [execution observations](fourth.json).
