# Startup cost of a seven-edit session

See the [local results](../../../docs/VERA-STARTUP-REVIEW.md),
[phase measurements](startup-phases.json), [comparison](startup-cli.json),
[raw times](startup-session.json) and [paired differences](startup-cost.json).

The archived worker and proof sources are at
[51be3b928](https://github.com/wavect/semaprax/tree/51be3b928).
Use that revision for the original live commands. For the newer worker,
follow the [parallel startup comparison](PARALLEL.md).

## Check the archive

Run `python3 -I -B benchmarks/cross-language-v1/vera/audit_startup.py`
from the repository root with Python 3.13. This uses the standard library
and checks the committed files against their expected digests. It binds
the sampled builds and graph digests to the recorded revision, checks compiler
identities across the measured worker, standard CLI and native receipt,
recomputes the paired summary and checks all six native outcomes and the
70 distinct instruction locations. It does not rerun Lean, recompile the
programs or attest to wall clocks. For the controls, run
`python3 -B -m unittest -v test_audit_startup` from this directory.

The archive path admits the old worker only for the exact saved session
and CLI capture together. It checks the prior worker and changed proof
sources against their recorded pins. Unchanged files are still read from
the checkout. The live comparison requires the current worker source.

## Build and measure

Use the [private build prerequisites](README.md#build-and-measure-the-private-worker)
and the pinned Vera environment. Start with a new private scratch directory
and a private Cargo target in this worktree. Run each step separately.
The optional profile requires a compatible LLVM pass manager. It keeps
overflow checks, disables library debug assertions and applies LLVM O1
to individual library modules. The CLI, worker and timing probe link
the same library. The CLI uses the ordinary `src/main.rs` entry point.
The manifest records the compiler version, library flags and file digests.
Save the selected library before building another profile as Cargo can
replace its unqualified output path.

```sh
export TMPDIR="$SCRATCH" CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
export CARGO_BUILD_JOBS=1
dir=benchmarks/cross-language-v1/vera
"$PYTHON" -I -B scripts/graph_review/build_worker.py --companions --optimized \
  --output "$SCRATCH/preview-worker" > "$SCRATCH/build.json"
SPX="$SCRATCH/semaprax"
LIB=$(jq -r .library "$SCRATCH/build.json")
trial="$dir/fast_trial.py"
cp "$dir/recursion/good.spx" "$SCRATCH/snapshot.spx"
(
  set -e
  cd "$SCRATCH"
  "$SPX" graph snapshot.spx > reference.graph
  for i in 1 2 3
  do
    ./first-graph > "phase$i.json"
    test "$(jq -r .graph "phase$i.json")" = \
      "sha256:$(shasum -a 256 reference.graph | cut -d ' ' -f1)"
  done
)
```

Repeat in a separate directory without `--optimized` for the development
comparison. Each fresh probe times one parse, verification and graph
serialization followed by five repetitions. It checks every graph against
the first one. The shell checks the digest including the CLI newline.
The phase clocks exclude process startup, final hashing and output.
The session clock below includes child startup and shutdown.

Use the [one-start timing run](README.md#use-one-worker-from-the-baseline-onward)
and [standard CLI comparison](README.md#check-every-worker-reply-with-the-standard-cli)
from the same checkout, worker, compiler library and pinned Vera environment.
Then run this offline check from the repository root.

```sh
dir=benchmarks/cross-language-v1/vera
"$PYTHON" -I -B "$dir/startup_cost.py" \
  --session "$SCRATCH/one-start.json" --comparison "$SCRATCH/compared.json" \
  --historical "$dir/resident-session.json" > "$SCRATCH/startup.json"
```

Omit `--historical` to skip the comparison with the archived fast session.
The offline check uses only the Python standard library. Run its controls
with `(cd "$dir" && "$PYTHON" -B -m unittest -v test_startup_cost)`.

## Reading the result

Each of `repeated` and `distinct` has three rotations of fresh sessions.
Each row of `pairs` keeps the run order, all three raw samples and the
resident SEMAPRAX time minus Vera's time in nanoseconds. A negative value
means SEMAPRAX took less time. `elapsed_ns` covers the seven proposals.
`total_ns` includes initialization and teardown for that same sample.

- `fast_minus_vera_ns` subtracts independently computed phase medians.
  Use its total to budget a single seven-edit session. Adding phase medians
  can give a different result.
- `median_paired_delta_ns` takes the median of the three within-rotation
  differences. It can differ from the difference of medians.
- `fast_minus_historical_fast_ns` compares current and archived fast
  medians. These runs happened separately and have no rotation pairing.
  Machine load and tool changes may affect the difference.

The **estimated** break-even uses the difference of total medians for the
first batch and adds the difference of preview medians for each further
batch in the same session. `first_nonpositive_batch` is the first batch
count at which the projected cumulative difference is zero or negative.
A null value means no such count. When the initial lead would disappear,
`last_nonpositive_batch` reports the last projected tie or win.
The 128-proposal session limit permits 18 complete batches of seven.
This projection assumes fixed per-batch cost. Only one batch per fresh
session was measured. Subsequent cache reuse, changed edits or memory
pressure can change the result.

## Evidence boundary

The checker binds both input digests and the analyzer digest. It compares
the captures' worker and library identities, checks independent CLI identity,
rehashes checkout sources using the archived manifest, and requires the
recorded runtime environment. The two archived captures are pinned by digest.
They fix the workloads, rotation, decisions, Vera replies, work counts and
ordered CLI calls including invocations, exit statuses, byte lengths and
output hashes. Cache byte counts may vary with binary size. Setup and
preview reads must agree with one pair of pinned file sizes in both workloads.

The timing driver checks fresh SEMAPRAX replies against a cold oracle.
When the compiler and preview engine match the archive, every report digest
must match the archived digest at the same position, even when the optional
historical timing comparison is omitted. Changes to either producer can
change the report bytes. For those builds the offline check can only verify
consistent digests for repeated input bytes across both workloads and
distinct digests for different inputs. Work counts
come from separate instrumented runs. The checker cannot authenticate clocks,
prove which binaries ran, or recover absent output bytes from a digest.
Repeat both live runs to obtain new measurements.
