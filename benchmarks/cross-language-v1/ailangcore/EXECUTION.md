# Reproduce the recursive execution comparison

Read the [analysis](../../../docs/AILANGCORE-EXECUTION-REVIEW.md) and
the local [execution records](execution.json), [timing samples](times.json)
and [scalar batch costs](scalar_cost.json).

## Inputs

Use the [SDK and Python prerequisites](README.md#inputs) from the diagnostic
study on a Darwin arm64 host. Use a private writable scratch directory on
the build volume. Set `NODE` to a trusted absolute Node 24 path, `SPX` to
the SEMAPRAX CLI and `PY` to Python 3.13 with both tokenizer tables already
cached. This run used Node 24.15.0. No subject helper is needed. The checkout
and release are separate inputs. Pin `AILANG` to the clean [upstream
commit](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/README.md), `SDK_ARCHIVE` to the checked beta.58 tarball
and `SCRATCH` to an existing absolute directory. Use the same host and
tools to compare receipts. No command installs software or fetches a release.

Run these from the repository root, one step at a time.

```sh
t=benchmarks/cross-language-v1/ailangcore
export TMPDIR="$SCRATCH"
set -- --node "$NODE" --compiler "$SPX" --scratch "$SCRATCH" \
  --archive "$SDK_ARCHIVE" --upstream "$AILANG"
"$PY" -I -B "$t/execution.py" "$@" > "$SCRATCH/builds.json"
"$PY" -I -B "$t/execution.py" "$@" --verify "$SCRATCH/builds.json" > "$SCRATCH/rebuilt.json"
cmp "$SCRATCH/builds.json" "$SCRATCH/rebuilt.json"
"$PY" -I -B "$t/execution.py" "$@" --verify "$SCRATCH/builds.json" --time > "$SCRATCH/times.json"
"$PY" -I -B "$t/scalar_cost.py" --node "$NODE" --compiler "$SPX" \
  --scratch "$SCRATCH" > "$SCRATCH/scalar_cost.json"
"$PY" -I -B -m unittest discover -s "$t" -p test_execution.py -v
```

## What the runners do

[execution.py](execution.py) substitutes exactly one integer in each of
[sum.aos](sum.aos) and [sum.spx](../../../proofs/darwin-sum/sum.spx).
It rejects a changed upstream fixture, unknown SDK digest, unexpected
archive member type or disagreement in full output, stderr or exit.
Every invocation builds all four input pairs under fresh paths. The
root SDK launcher compiles to AiBC1 with `--no-cache`. The pinned app is
then passed to the SDK runtime. Trusted SEMAPRAX builds use the ordinary
native and web targets. The interpreter is a separate result check.
The n=64 probes also run the original upstream file and the modular CLI,
with and without an explicit bootstrap compiler.

The [execution profile](sdk.sb) wraps the SDK commands and all five timed
routes. It restricts networking, writable paths and reads from user
directories. Use trusted tools, input archives and private scratch even
with the profile. The SEMAPRAX compiler runs outside that profile.
The [Node adapter](invoke.mjs) uses no WASI preopens or inherited guest
environment. The WASI VM reads AiBC1 from stdin. The browser build uses
the packaged Emscripten module with a local Wasm instantiation hook and
a virtual `/app.aibc1`. The SEMAPRAX web package uses its generated
`instantiateBytes` and `semaprax_main`. There is no DOM, browser launch,
network fetch or persistent process.

`--verify` compares deterministic bytes before reporting, including
tool and program digests. A different toolchain can legitimately differ.
`--time` requires this comparison to pass, then publishes timing samples
bound to the freshly computed record. The clock covers subprocess
creation through collection of both streams. One untimed call per route
precedes ten rotated trials at 64. Each route occupies each of the five
positions twice. The second cycle reverses order. Build, SDK extraction,
oracle computation and archive verification are outside the clock.
All samples include the sandbox launcher. Cache state is uncontrolled.

[scalar_cost.py](scalar_cost.py) is a separate SEMAPRAX experiment. It
builds the same module as a public scalar package and checks all replies
against independently summed integers. Each of six rounds times both
strategies, alternating which goes first after an untimed pass. Each
launch includes Node startup and the [batch reader](../../../scripts/target_review/SCALAR_BATCH.md).
The reader executes trusted local binding code without the SDK sandbox.
A request contains no newline. Each reply includes its final newline.
Token counts add individual frames, with no cross-frame merging.

The [offline tests](test_execution.py) check the committed archive hashes,
current drivers, tokenizer counts, program results, status projection,
trial order, dispersion and negative controls. They cannot reconstruct
elapsed time, recompile artifacts or establish the provenance of a host.
