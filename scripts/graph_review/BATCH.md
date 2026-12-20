# Compare alternative edits to one baseline

For a single correction use an [edit preview](PREVIEW.md). When several
proposals are already available, `batch.py` can check them together. Every
file is compared to the same saved input. Alternatives never build on one
another. This command writes no source and grants no publication authority.

Use absolute paths to a trusted compiler, the Python environment described
in [body proofs](BODY_PROOF.md), private scratch and standalone UTF-8 files.
The baseline must pass the pure scalar body proof. Supply between one and
sixteen candidate files in decision order.

```sh
check_alternatives() {
  "$PYTHON" -I -B scripts/graph_review/batch.py \
    --compiler "$SPX" --scratch "$SCRATCH" --before "$BASE" \
    --after "$FIRST" --after "$SECOND" "$@"
}
check_alternatives > "$SCRATCH/alternatives.json"
check_alternatives --verify "$SCRATCH/alternatives.json" --compact --max-bytes 512
```

Read the decision for each candidate, even when the process exits nonzero.

| Exit | Meaning |
| --- | --- |
| 0 | All alternatives clear within this profile. |
| 2 | Refusal, including malformed inputs, compiler rejection, stale evidence or a limit. No partial output. |
| 3 | At least one alternative is refuted. |
| 4 | At least one alternative needs review and none is refuted. |

`semaprax.batch-preview.v1` contains the baseline source digest, tool and
compiler digests, `rows` and `reports`. A row is
`[version, source_digest, decision, report_index]`. Versions and indices
are zero-based. The first occurrence of each distinct full response defines
its index. Storage deduplication can also cover repeated failures. Only clear
results qualify for [in-batch reuse](INCREMENTAL.md#batch-previews).
A clear decision does not guarantee behavior outside the checked contract.

`--compact` emits `semaprax.batch-decisions.v1` with every decision in order
and a digest of the full receipt. Keep the full form for `--verify`, which
regenerates each pair independently including repeats. Replay compares the
entire regenerated document to the supplied bytes. Paths do not identify
revisions. Identical bytes at another location represent the same input.

Inputs have a 1 MiB per-file limit. Candidate bytes and edit packet bytes
each have an 8 MiB aggregate limit. All individual responses together,
counting duplicates, must fit in 4 MiB. The deduplicated full document with
its envelope must also fit in 4 MiB. `--max-bytes` limits the selected
output. If the decisions cannot fit, no decision is emitted. All tools assume
trusted executables and steady local files. Endpoint checks can miss a change
that is reverted between reads. No editor or workspace protocol is changed.

## Compile distinct alternatives together

With a compiler that supports `graph --batch-json`, use the same
`check_alternatives` function with `--graph-batch`. For example, save the
ordinary full output of `check_alternatives --graph-batch` and pass that
path to `check_alternatives --verify`. The two modes produce the same
receipt for the same decisions, exact tools, sources and graph bytes.
Replay always uses the individual cold compiler paths, even when
`--graph-batch` is present. The default continues to use separate graph
invocations.

This option shares one verified compiler invocation across distinct new
candidate graphs. It adds [graph request and response bounds](INCREMENTAL.md#one-compiler-invocation-for-candidate-graphs).
An unsupported compiler, malformed response or any rejected candidate
refuses the whole request. No partial result is published and there is no
silent retry through another path.

## Run one compiler from baseline through replay of a witness

The Unix worker is opt-in. Use the same trusted private scratch directory,
Python, baseline and alternatives as above. The [builder](build_worker.py)
uses cached dependencies, one Cargo job and a private target under this
worktree. Choose a new worker output path. Keep the build inventory for
reproduction.

```sh
export TMPDIR="$SCRATCH" CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
SPX="$SCRATCH/preview-worker"
"$PYTHON" -I -B scripts/graph_review/build_worker.py \
  --output "$SPX" > "$SCRATCH/build.json"
check_alternatives --resident > "$SCRATCH/full.json"
check_alternatives --resident --compact
check_alternatives --verify "$SCRATCH/full.json"
```

For the opt-in [startup comparison](../../benchmarks/cross-language-v1/vera/STARTUP.md),
add `--optimized --companions`. This builds a worker, the standard CLI
and a graph timing probe against one library. The default profile and
the worker protocol are unchanged.

A fresh resident request checks the baseline and every new proposal in
one compiler. Full and compact replies use the same schema and budgets
as the ordinary command. Keep the worker executable as `--compiler`
for independent cold verification. Combining `--resident` with `--verify`
or `--graph-batch` refuses the request. In a long-lived Python process
[keep the same worker across multiple batches](INCREMENTAL.md#start-the-worker-before-checking-the-baseline).
See the [latency study](../../docs/VERA-RESIDENT-REVIEW.md) for costs
with and without initialization.
