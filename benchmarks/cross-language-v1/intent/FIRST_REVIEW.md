# Compare first use of checked lint across builds

Use the [same isolated setup](BURSTS.md) as the six-edit study. The
[portable observation](first_review.json) contains tool identities,
the exact digest of the optimized transcript, LSP timing samples and
separate compiler calls. It excludes local paths. A timing record is
an observation by a trusted operator. It cannot certify elapsed time.

## Reproduce

Use the same compiler sources, dependencies, base development CLI and
other tools as the [pinned development archive](bursts.json). The
comparison deliberately refuses unrelated tool identity changes.
The [private builder](../../../scripts/graph_review/build_worker.py)
requires a Unix host with a compatible LLVM pass manager and dependencies
already available offline. Use a private, absolute `CARGO_TARGET_DIR`
inside this worktree's `target`. Set `SPX` to the development executable.
Keep it separate from the new companion output. Run each step in order.

```sh
export TMPDIR="$SCRATCH" CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
export CARGO_BUILD_JOBS=1
t=benchmarks/cross-language-v1/intent
out="$SCRATCH/fast"
mkdir "$out"
"$PY" -I -B scripts/graph_review/build_worker.py --optimized --companions \
  --output "$out/preview-worker" > "$out/build.json"
set -- --compiler "$out/semaprax" --intentc "$INTENTC" --upstream "$INTENT" \
  --scratch "$SCRATCH" --frontend "$fe" --thera "$TH"
"$PY" -I -B "$t/bursts.py" "$@" --timings > "$out/first.json" 2> "$out/times.json"
"$PY" -I -B "$t/bursts.py" "$@" --verify "$out/first.json" > "$out/repeat.json"
cmp "$out/first.json" "$out/repeat.json"
"$PY" -I -B "$t/first_review.py" --development "$SPX" --compiler "$out/semaprax" \
  --scratch "$SCRATCH" --archive "$out/first.json" --timings "$out/times.json" \
  --build "$out/build.json" > "$out/summary.json"
"$PY" -I -B -m unittest discover -s "$t" -p test_first_review.py -v
```

The builder links the standard CLI entry point to a library compiled
with per-module LLVM O1, 512 codegen units, overflow checks enabled,
debug assertions disabled and panic abort. The probe and preview worker
are companion artifacts. The language server uses only the CLI. This
private profile changes panic handling and has no production approval.

## Read the result

[`first_review.py`](first_review.py) reconstructs the expected transcript
from the original wire archive and the new CLI identity. Only compiler
digests and their dependent historical hashes can change. It then
compares the complete canonical bytes, including every request, reply,
token cost and nested replay. The development archive, editor driver
and upstream tools remain fixed. The offline test verifies the published
record and exercises negative controls.

For each of three trials per CLI the probe starts a fresh worker and
records three consecutive durations in nanoseconds under `phases_ns`.
The first includes compiler startup and an ordinary verdict. The second
measures the first checked lint call on the same input. The third repeats
it. This probe uses the adapter's worker and evidence validation directly.
It omits editor launch, protocol initialization and LSP messages. Check
`samples` for the separate end-to-end measurements. The two sets of
durations must not be added together.
