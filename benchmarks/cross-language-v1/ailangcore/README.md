# Replay AiLangCore and SEMAPRAX

See [Bulk indexes](SCALE.md) for the 100,000-key query, actual movement and process timings.

See [Released maps](MAPS.md) and [paired map measurements](MAP-PAIR.md)
for builder behavior, application source costs and ordered insertion work.

See [Signed arithmetic and literal entries](NUMBERS.md) for released numeric behavior and the follow-up application source comparison.

See [Text and debugging](TEXT.md) for Unicode operations, interpreter traces and the wider scalar host.

See [Web string search](STRING-SEARCH.md) for before-and-after SEMAPRAX host timings on repeated UTF-8 prefixes.

For the later matched application and Wasm batch measurements, see [Execution](EXECUTION.md).

Read the [analysis](../../../docs/AILANGCORE-REVIEW.md) or inspect the
[local observations](local.json). This experiment uses AiLangCore's
[AiLang](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/README.md). The [Sunholo AILANG study](../ailang/README.md)
covers a different project.

## Inputs

Use a private working directory on macOS ARM64. Set `SCRATCH` to its
canonical absolute path and `CARGO_TARGET_DIR` to a private absolute
directory under this checkout's `target`. Set `PY` to the absolute path
of Python 3.13 with tiktoken 0.12.0 and set `TIKTOKEN_CACHE_DIR` to the
prepared cache for both encodings. Run from the repository root with
the locked crates already available offline. Use the same SEMAPRAX CLI
and matching library for the local package helper. Use the `libsemaprax-*.rlib` dependency artifact produced alongside
the CLI by the same focused Rust build. Match the artifact by its
compiler build output. Avoid the unqualified library if a different
profile was built more recently. The development CLI is the ordinary `semaprax` binary from the focused
Rust tests. Set `SPX` and `LIB` to their absolute paths.

Independently acquire the pinned checkout and the
[beta.58 release archive](https://github.com/AiLangCore/AiLang/releases/tag/v0.0.1-beta.58)
before replay. Use `AILANG` for a clean checkout at
`4d7b14311bff60a00511b48781fe965795a8fd64` and `SDK_ARCHIVE` for the
absolute path of `ailang-0.0.1-beta.58-osx-arm64.tar.gz`. The driver
checks SHA-256 `07e56df390f51263ee17dffa417c4d46a09aa4d10bba0be2b5e574bb37a47143`
before extracting regular files and directories into scratch. Review
the tools and [execution profile](sdk.sb) first. It restricts networking,
filesystem writes and access to user files for these SDK probes. It is
a local test configuration for trusted programs. It does not establish
a general containment guarantee.

## Run one step at a time

```sh
export TMPDIR="$SCRATCH"
t=benchmarks/cross-language-v1/ailangcore
rustc --edition=2021 scripts/project_dependency_review/subject_fixture.rs \
  --extern semaprax="$LIB" -L dependency="$CARGO_TARGET_DIR/debug/deps" \
  -o "$SCRATCH/subject_fixture"
set -- --compiler "$SPX" --scratch "$SCRATCH" --helper "$SCRATCH/subject_fixture" \
  --archive "$SDK_ARCHIVE" --upstream "$AILANG"
"$PY" -I -B "$t/study.py" "$@" > "$SCRATCH/first.json"
"$PY" -I -B "$t/study.py" "$@" --verify "$SCRATCH/first.json" > "$SCRATCH/repeat.json"
cmp "$SCRATCH/first.json" "$SCRATCH/repeat.json"
"$PY" -I -B -m unittest discover -s "$t" -p test_study.py -v
```

The [driver](study.py) accepts only explicit local tool paths. It does
not install the SDK, execute the submitted programs, or select paths
from a previous run. A different build, tool identity, platform or
version can change the archive. The repeat step checks exact bytes
against the first run on the same host. The [offline tests](test_study.py)
validate the committed record without invoking the SDK or compiler.
They recompute traffic for both encodings, expand runs from full rows,
check selected messages, compare the changed import permissions, and
verify the two paths to the shared package.

The records cover stdout as emitted, including final newlines. Batch
requests are compact UTF-8 arrays without a trailing newline. A focus
request uses the original source bytes. Sum request and response token
counts separately for each encoding. The focus experiment sends the
selected source once after triage. The standalone file reader performs
its own fresh validation when run separately. Its printed listing and
focused output have separate measurements under `reviews`.
