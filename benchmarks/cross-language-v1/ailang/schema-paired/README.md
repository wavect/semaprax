# Paired JSON Schema probe

`corpus.py` supplies byte-exact shared schemas, documents, and expected Draft
2020-12 validity. The proposed AILANG implementation comes from PR 2865 at
revision `22c45efcdbdff4cb3ee51bead642a512d666624b`, module SHA-256
`069cf24e870db37661eb672fda118632160341aae3f0c320d91a1d2c5feb8719`.
The evaluator is the pinned AILANG v1.2.0 release binary SHA-256
`69e52462743ebd117a0b888f3b543dc7c8519d1d8c7fcaee40f29cb8c4314992`.
This measures proposed source on the release runtime, not a released stdlib.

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
