# Compare serial and parallel startup

The [Vera XV review](../../../docs/VERA-PARALLEL-REVIEW.md) reports
both seven-edit sessions and a separate experiment that isolates worker
initialization. All timings are local. Python is already running. A
first-ever launch on a machine may incur additional loader or signing
costs. The measurements use new processes with no file-cache flush.

## Reproduce

Use the [private worker prerequisites](README.md#build-and-measure-the-private-worker)
and the pinned Vera environment. Set `PYTHON`, `LSP_DIR` and `SCRATCH`
to absolute paths. Start with a new, empty private directory, a private
Cargo target and cached dependencies. Work from the repository root.
Run each command separately.

```sh
export TMPDIR="$SCRATCH" CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
export CARGO_BUILD_JOBS=1
dir=benchmarks/cross-language-v1/vera
worker="$SCRATCH/preview-worker"
"$PYTHON" -I -B scripts/graph_review/build_worker.py --optimized --companions \
  --output "$worker" > "$SCRATCH/build.json"
lib=$(jq -r .library "$SCRATCH/build.json")
SPX="$SCRATCH/semaprax"
"$PYTHON" -I -B "$dir/parallel_trial.py" --compiler "$worker" \
  --scratch "$SCRATCH" > "$SCRATCH/launch.json"
"$PYTHON" -I -B "$dir/compare_worker.py" --worker "$worker" --cli "$SPX" \
  --library "$lib" --scratch "$SCRATCH" --lsp-dir "$LSP_DIR" \
  > "$SCRATCH/cli.json"
"$PYTHON" -I -B "$dir/fast_trial.py" --compiler "$worker" --library "$lib" \
  --resident --one-start --scratch "$SCRATCH" --lsp-dir "$LSP_DIR" \
  > "$SCRATCH/session.json"
"$PYTHON" -I -B "$dir/startup_cost.py" --session "$SCRATCH/session.json" \
  --comparison "$SCRATCH/cli.json" --historical "$dir/resident-session.json" \
  > "$SCRATCH/cost.json"
```

The archived run relinked only the changed worker against the cached library
and dependencies selected by the [previous offline build](STARTUP.md).
The [portable manifest](parallel-build.json) records their SHA-256 digests.
It retains the prior CLI and first-graph probe. The commands above rebuild
all three companions. A different toolchain can produce different bytes
or a layout outside the native validator. Follow the [native reproduction
steps](../../../proofs/darwin-countdown/README.md#reproduce) for the linked
countdown experiment on Darwin arm64.

## Interpret the clocks

[Launch pairs](parallel-launch.json) alternate order across ten pairs.
For each process the clock starts before spawn and ends after the child
exits on EOF. Both modes run the same fixed formatter calls and checked
snapshot. Each must return exactly one readiness line, exit zero, leave
the private directory empty and write nothing to stderr. This comparison
includes no user program, solver inventory or edit proposals.

[Session timings](parallel-session.json) include fresh setup, seven
proposals and teardown. Each of three rotations also times the ordinary
SEMAPRAX path and Vera. The timer checks cold replies outside the measured
interval. The [CLI comparison](parallel-cli.json) verifies actual bytes
from the ordinary compiler. [Paired costs](parallel-cost.json) include
the signed differences, input identities and a historical comparison to
the earlier resident build. The separate launch timer is never subtracted
from a session measurement.

## Check the archive

```sh
python3 -I -B benchmarks/cross-language-v1/vera/audit_parallel.py
(cd benchmarks/cross-language-v1/vera && python3 -B -m unittest -v test_audit_parallel)
```

The standard-library audit verifies saved digests, recomputes summaries,
connects worker and CLI identities to the shared compiler library, and
compares native inputs, executable hashes and outcomes with the preceding
study. It checks the current proof sources and cross-checks the entry,
status arena and output records. This is a consistency check. It cannot
establish wall-clock authenticity or replace rebuilding and rerunning Lean.
