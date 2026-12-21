# Reproduce the fourth Intent comparison

[Review](../../../docs/INTENT-INTERACTIONS-REVIEW.md) · [Local observations](interactions.json) · [Driver](interactions.py)

## Prerequisites

Follow the [third study's setup](RERUNS.md#inputs) including the pinned
[Intent checkout](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/README.md), compiled Intent CLI, Rust tools,
private target, offline tokenizer cache and scratch directory outside a
Cargo workspace. Also provide Clang for native SEMAPRAX builds. Use a
trusted checkout and trusted tools. The experiment executes generated
code on the local host with your permissions. It runs one child at a time.

The recorded host used macOS on Apple silicon. The SEMAPRAX debug binary
came from a targeted test build with a single build job, debug info off
and incremental compilation off. Tool hashes identify the supplied files.
A rebuild or a different SDK can change the bytes of a native executable.
The driver checks the clean upstream commit separately. It cannot certify
the origin of a supplied tool or all of its transitive dependencies.

## Collect twice

Run from the SEMAPRAX root with absolute paths. Each invocation checks
the previous three archives and repeats the third study's upstream tests.
It then generates fresh tests in private directories, runs project and
pair checks, compiles each selected portable case separately and
rechecks tool identities.

```sh
t=benchmarks/cross-language-v1/intent
set -- --compiler "$CARGO_TARGET_DIR/debug/semaprax" --intentc "$SCRATCH/intentc" \
  --upstream "$INTENT" --node "$(command -v node)" --cargo "$(command -v cargo)" \
  --rustc "$(command -v rustc)" --clang "$(command -v clang)" \
  --scratch "$SCRATCH" --cargo-scratch "$CARGO_SCRATCH"
"$PY" -I -B "$t/interactions.py" "$@" > "$SCRATCH/interactions.json"
"$PY" -I -B "$t/interactions.py" "$@" --verify "$SCRATCH/interactions.json" > "$SCRATCH/repeat.json"
cmp "$SCRATCH/interactions.json" "$SCRATCH/repeat.json"
```

An exact comparison across hosts needs identical inputs and artifacts.
Use the local first pass for replay. To check the committed archive
without starting either compiler, use the same Python environment and
cached tokenizer data.

```sh
"$PY" -I -B -m unittest discover -s benchmarks/cross-language-v1/intent -p test_interactions.py -v
```

## What the archive contains

- `generated` retains the complete files from `intentc test-gen --emit`,
  the emission messages and JavaScript test responses. The mixed-type
  compiler diagnostic includes an absolute temporary directory. Only that
  directory prefix is removed before recording and tokenizing it. The
  driver checks for exactly one occurrence and the expected diagnostic.
- `summaries` runs the [project fixture](suite.spx) with the manifest and
  entry module from [reruns.py](reruns.py). `intent` repeats the original
  [Intent test cases](suite.intent).
- `pairs` measures [mixed inputs](mixed.spx), a [wide square](wide.spx)
  and deterministic variants constructed by `programs` in the driver.
  [Pair coverage](../../../scripts/verification_audit/PAIRS.md) credits
  calls that return. The guided search runs separately.
- `portable` keeps each target result. The driver removes only the
  fixture's test entry. The [portable command](../../../scripts/verification_audit/PORTABLE.md)
  adds its own checked entry for each named root.

Each text record includes its exit, stream, bytes, digest and tokenizer
costs. The full record includes generated code separately from CLI
responses. Costs exclude request text, compilation, timing and in-process
work. No measurement here establishes throughput or a machine-code proof.
