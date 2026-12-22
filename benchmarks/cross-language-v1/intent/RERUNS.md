# Reproduce the Intent test runner comparison

[Review](../../../docs/INTENT-TESTS-REVIEW.md) · [Captured responses](reruns.json) · [Driver](reruns.py)

## Inputs

Use the [first study's build instructions](README.md#inputs) for the
SEMAPRAX binary, Intent checkout and Go CLI, private scratch space and
offline Python tokenizer environment. This run needs Node, Cargo and
rustc. It uses neither the Thera frontend nor Z3. Set `CARGO_SCRATCH`
to an absolute, writable temporary directory outside any Cargo workspace.
Intent writes a temporary Rust package there. Put real executables on
`PATH` for `cargo`, `rustc` and `node`. A shim needing a user home may
fail under the isolated environment. Use trusted tools and fixtures.
This comparison runs generated JavaScript and Rust on the host.

## Live replay

Run from the SEMAPRAX root. Each pass makes fresh directories for the
two languages and the independent coverage example. The Cargo child
runs offline with one build job and a fresh target directory.

```sh
t=benchmarks/cross-language-v1/intent
set -- --compiler "$CARGO_TARGET_DIR/debug/semaprax" --intentc "$SCRATCH/intentc" \
  --upstream "$INTENT" --node "$(command -v node)" --cargo "$(command -v cargo)" \
  --rustc "$(command -v rustc)" --scratch "$SCRATCH" --cargo-scratch "$CARGO_SCRATCH"
"$PY" -I -B "$t/reruns.py" "$@" > "$SCRATCH/reruns.json"
"$PY" -I -B "$t/reruns.py" "$@" --verify "$SCRATCH/reruns.json" > "$SCRATCH/repeat.json"
cmp "$SCRATCH/reruns.json" "$SCRATCH/repeat.json"
```

The driver checks the clean [Intent revision](https://github.com/lhaig/intent/blob/c8933f0a461db854597328f609464dac695ef7d1/README.md), previous
study digests, fixture bytes and tools. Rebuilding an executable can change
the archive even if every verdict agrees. Executable digests identify the
supplied files. They cannot establish build provenance. Use `--verify`
with the committed archive only when the inputs match.

## Inspect offline

```sh
"$PY" -I -B -m unittest discover -s benchmarks/cross-language-v1/intent -p test_reruns.py -v
```

The offline tests bind the archive, drivers and fixtures, count the exact
response bytes again with both tokenizers and check the recorded outcomes.
They do not launch either compiler. The [Intent](suite.intent) and
[SEMAPRAX](suite.spx) files are the initial test programs. The driver
constructs the manifest, edits, controls and separate
[coverage example](../../../scripts/verification_audit/SUITE.md).
Each record gives the exit status, stream, exact text and cost. Add costs
per response to model an interaction. Request tokens, tool startup, internal
compiler work and wall time are outside these totals.
