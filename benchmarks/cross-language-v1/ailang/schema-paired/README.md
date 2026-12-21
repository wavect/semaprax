# Paired JSON Schema probe

`corpus.py` supplies byte-exact shared schemas, documents, and expected Draft
2020-12 validity. The AILANG implementation comes from PR 2865 at
revision `22c45efcdbdff4cb3ee51bead642a512d666624b`, module SHA-256
`069cf24e870db37661eb672fda118632160341aae3f0c320d91a1d2c5feb8719`.
The evaluator is the pinned AILANG v1.2.0 release binary SHA-256
`69e52462743ebd117a0b888f3b543dc7c8519d1d8c7fcaee40f29cb8c4314992`.
The [merge](https://github.com/sunholo-data/ailang/pull/2865) at
`c7f344d909d970eb170830e4e910b526db978bcd` has the same module digest.
The selected release predates the merged module.

The scratch program compiles the shared schema once, calls `validateCompiled`
for each document, and checks that compilation refuses an unknown keyword. It
reports each validity decision and the returned instance paths and keywords,
checking every observation against the exact expected path and keyword, plus
elapsed process time. Classifications distinguish mismatches from probe
errors. The timer includes startup, compilation and all evaluations; it is not
per-document latency. The upstream module is copied into scratch with its module
declaration changed, an additional import, and the driver appended.

Run from the repository root with absolute paths and an existing private SSD
scratch directory. Use `--bytecode` for a separate bytecode observation.
Use `--strict-bytecode` for the release's strict bytecode mode. Set `--repeat`
from 1 through 128 to evaluate the five documents repeatedly after one schema
compilation. For repeated runs the report retains the first observations and
first mismatch, counts all mismatches, and includes a SHA-256 digest of the
complete stdout instead of reproducing it.

```sh
python3 -I -B benchmarks/cross-language-v1/ailang/schema-paired/probe.py --ailang "$AILANG" --module "$MODULE" --scratch "$SCRATCH"
```

The probe uses the existing macOS sandbox profile. It returns nonzero for
failures or divergences and prints raw process output in its JSON report. No
network access is required.

## Run the SEMAPRAX side

Follow the [batch preparation instructions](../../../../scripts/json_schema/BATCH.md)
for the private tools. Use Python 3.13 with tiktoken 0.12.0 and set
`TIKTOKEN_CACHE_DIR` to an existing offline cache of both encodings.
Run one command at a time.

```sh
D=benchmarks/cross-language-v1/ailang/schema-paired
python3 -I -B "$D/measure.py" --compiler "$SPX" --emitter "$EMITTER" \
  --cc "$CLANG" --scratch "$SCRATCH"
```

[measure.py](measure.py) requires normal assertions. It checks full bytes
against the interpreter, including offsets and schema pointers. The five
documents must yield the same ordered observations as [probe.py](probe.py).
The interactive capture feeds 128 frames with the independently derived
binding, then checks the ready line and every expanded reply. Both CLI
durations include Python process startup. The prepared samples measure
direct host calls including native launch, packet construction and replay,
without CLI transport. [Local SEMAPRAX results](local-semaprax.json) and
[local AILANG results](local-ailang.json) are observations on one Mac.
See [the analysis](../../../../docs/AILANG-TWENTY-EIGHTH-REVIEW.md)
for the boundaries of this comparison.

## Installed engine comparison

Use the [installation instructions](../../../../scripts/json_schema/RUNTIME.md)
and the absolute paths above. Time the builder separately when comparing
first use. Use an existing SSD scratch directory. On macOS, the comparison
requires sandbox-exec and a Python installation readable by the sandbox.
The upstream input is [the merged module](https://github.com/sunholo-data/ailang/blob/c7f344d909d970eb170830e4e910b526db978bcd/std/jsonschema.ail).
Assertions must be enabled.

```sh
D=benchmarks/cross-language-v1/ailang/schema-paired
set -- --engine "$ENGINE" --engine-pin "$ENGINE_PIN" --scratch "$SCRATCH"
python3 -I -B "$D/compare_runtime.py" "$@" --ailang "$AILANG" --module "$MODULE"
python3 -I -B "$D/measure_runtime.py" "$@" --compiler "$SPX" --emitter "$EMITTER" --cc "$CLANG"
python3 -I -B "$D/replay_runtime.py" "$@"
python3 -I -B scripts/json_schema/verify_runtime.py --scratch "$SCRATCH" \
  --compiler "$SPX" --emitter "$EMITTER" --cc "$CLANG" --node "$NODE"
python3 -I -B scripts/json_schema/verify_runtime.py --coverage --scratch "$SCRATCH" \
  --compiler "$SPX" --emitter "$EMITTER" --cc "$CLANG" --node "$NODE"
```

[Fresh processes](local-comparison.json) include one schema, a prepared
128-frame session and [six additional schemas](VARIANTS.md). The separate
[host measurements](local-runtime.json) compare full diagnostic bytes and
token counts. See the [replay selection](REPLAY.md), [case results](local-replay.json)
and [tool identities and backend cases](local-build.json) for the local
environment. The [study](../../../../docs/AILANG-TWENTY-NINTH-REVIEW.md)
explains the scope and timing differences.

The [expanded study](../../../../docs/AILANG-THIRTIETH-REVIEW.md) retains
the earlier captures above. Its [fourth workload](pattern_probe.py) adds
15 regular expression cases. See [timings](coverage-comparison.json),
[packet replay and costs](coverage-runtime.json), [354 decisions](coverage-replay.json)
and [both backend checks](coverage-build.json). Use the same commands with
a freshly built engine and its pin. The replay now requires every selected
decision to execute and match.

## Go pattern profile

Use the [engine and pattern compiler installation steps](../../../../scripts/json_schema/RE2.md)
with Go 1.26.12. Keep the offline cache settings in that shell. Use the
pinned AILANG executable, module file, Node executable and existing absolute
scratch directory as above. Run one command at a time from the repository root.

```sh
D=benchmarks/cross-language-v1/ailang/schema-paired
S=scripts/json_schema
go test -p=1 -count=1 -v "$S/re2/compile.go" "$S/re2/compile_test.go"
go build -p=1 -trimpath -buildvcs=false -o "$WORK/oracle" "$D/re2_corpus.go"
set -- --re2-compiler "$RE2_COMPILER" --re2-pin "$RE2_PIN" --scratch "$SCRATCH"
python3 -I -B "$S/verify_runtime.py" "$@" --compiler "$SPX" \
  --emitter "$EMITTER" --cc "$CLANG" --node "$NODE"
set -- "$@" --engine "$ENGINE" --engine-pin "$ENGINE_PIN"
python3 -I -B "$D/replay_re2.py" "$@" --oracle "$WORK/oracle" \
  --fixture "$(go env GOROOT)/src/regexp/testdata/re2-search.txt"
python3 -I -B "$D/replay_runtime.py" "$@"
python3 -I -B "$D/compare_advanced.py" "$@" --ailang "$AILANG" --module "$MODULE"
```

The [search replay](replay_re2.py) pins the input file before invoking the
independently built [oracle](re2_corpus.go). It compares each admitted
partial match with Go and the fixture. The explicit syntax controls must
be refused by both Go and the optional compiler. The [paired runner](compare_advanced.py)
checks prepared and ordinary sessions, ordered diagnostics and packet
expansion. [The study](../../../../docs/AILANG-THIRTY-FIRST-REVIEW.md)
links all four captures and explains what was timed.

## Compiled session verdicts

The older probes above predate the release of the library. The
[session driver](session_replay.py) imports the bundled `std/jsonschema`
in the Darwin arm64 AILANG v1.3.0 release and uses `compile` once per
schema. It invokes `validateCompiled` on twelve JSON values. The same
lexical inputs go through full and compact SEMAPRAX v6 sessions. Each
tool must agree with the independent expected verdicts. The complete
offline expansion must match the full live reply byte for byte.

Use trusted absolute tool paths, Python 3.13 with tiktoken 0.12.0, locally
cached cl100k_base and o200k_base encodings, a pinned v6 engine, and a
private scratch directory. Run inside a host sandbox denying network,
home access and writes outside private scratch.

```sh
python3 -I -B benchmarks/cross-language-v1/ailang/schema-paired/session_replay.py \
  --engine "$ENGINE" --engine-pin "$ENGINE_PIN" --ailang "$AILANG" \
  --scratch "$SCRATCH" > "$SCRATCH/session-replay.json"
```

The [receipt](session-replay.json) measures both directions of the
SEMAPRAX compact session. It compares sharing a handshake with keeping
one complete handshake alongside each separately archived packet.
An archive can already deduplicate the handshake externally. The figures
exclude trusted out-of-band pins and frame count, CLI setup, and expanded
output. AILANG contributes verdicts only.
