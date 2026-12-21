# Replay the text and debug study

Read the [analysis](../../../docs/AILANGCORE-TEXT-REVIEW.md) or inspect
the local [SDK and SEMAPRAX observations](text.json), [compiled cursor
exchange](query_cost.json) and [widened batch timings](scalar_wide.json).

## Inputs and commands

Use the [previous study's prerequisites](EXECUTION.md#inputs) including
the verified AiLangCore beta.58 archive, clean upstream checkout and
cached tokenizer tables. Set `PY`, `NODE`, `SPX`, `SCRATCH`, `AILANG`
and `SDK_ARCHIVE` to absolute paths. Use a private, trusted scratch
directory on the build volume. These instructions assume Darwin arm64,
Apple Clang, Python 3.13 with tiktoken 0.12.0 and Node 24.15.0. Use a
fresh directory for captures. Run each step from the repository root.

```sh
t=benchmarks/cross-language-v1/ailangcore
export TMPDIR="$SCRATCH"
set -- --node "$NODE" --compiler "$SPX" --scratch "$SCRATCH"
"$PY" -I -B "$t/text.py" "$@" --archive "$SDK_ARCHIVE" --upstream "$AILANG" > "$SCRATCH/text.json"
"$PY" -I -B "$t/text.py" "$@" --archive "$SDK_ARCHIVE" --upstream "$AILANG" \
  --verify "$SCRATCH/text.json" > "$SCRATCH/repeat.json"
cmp "$SCRATCH/text.json" "$SCRATCH/repeat.json"
"$PY" -I -B "$t/query_cost.py" "$@" > "$SCRATCH/query.json"
"$PY" -I -B "$t/query_cost.py" "$@" --verify "$SCRATCH/query.json" > "$SCRATCH/query-again.json"
cmp "$SCRATCH/query.json" "$SCRATCH/query-again.json"
"$PY" -I -B "$t/scalar_cost.py" "$@" > "$SCRATCH/wide.json"
"$PY" -I -B -m unittest discover -s "$t" -p test_text.py -v
"$PY" -I -B -m unittest discover -s "$t" -p test_execution.py -v
```

## What a successful replay means

[text.py](text.py) pins the same release and toolchain as the previous
[execution study](EXECUTION.md). SDK runs use the [local profile](sdk.sb).
The driver runs the original debug fixture directly and checks the seven
files produced by the root launcher. It substitutes `<SDK>` for the
absolute extraction directory in debug artifacts and stderr before
recording sizes and hashes. The measured output comparison uses the
upstream sample's plain stdout golden without simulating its scenario.

Each text case builds a fresh AiLang entry with the packaged root driver
and inspects the full result in the bundled VM. Two expected refusals
must return the exact message without leaving a program. Accepted
payloads also run under the Node WASI and Emscripten adapters from
[invoke.mjs](invoke.mjs). No browser or desktop UI participates.

The SEMAPRAX half copies the [cursor Project](../../../examples/unicode-cursor-project/README.md)
into scratch. It changes only the entry file and export list, adding
`unicode.app.probe`. The driver requires identical checked graph queries
before and after formatting, verifies the imported stable ID, executes
the interpreter and native binary, and calls the same probe by ID in
the generated web package. The application entry uses literal bytes.
The Node probe supplies those bytes via `TextEncoder`. The full source
of each generated entry is in the archive.

[query_cost.py](query_cost.py) instead builds the unmodified Project.
It checks the five results, the request digest and the generated Wasm
digest twice and records both wire directions. Token counts exclude
shell quoting and include the reply newline. Both runners execute
trusted local toolchains and generated binding code. No saved record
selects a binary, grants authority or authenticates its producer.

The timing run uses the [same scalar procedure](EXECUTION.md#what-the-runners-do)
as before. Its medians will vary. Offline tests pin both historical
and current measurements, recompute traffic and statistics, and reject
altered results. A different toolchain can produce different native
or Wasm bytes. Compare repeat runs on the same host before drawing
conclusions from a changed digest.
