# Reproduce the local Thera comparison

See the [study](../../../docs/THERA-REVIEW.md) for conclusions and scope.
The [installed compiler follow-up](INSTALLED.md) has separate replay instructions.
The [third study](WORKFLOWS.md) counts whole exchanges and checks failure recovery.
The [fourth study](FEEDBACK.md) measures repair cycles and lints standalone examples.
The [fifth study](REPAIRS.md) exercises spelling proposals and example values.
The [sixth study](SESSIONS.md) holds a batch open and rechecks lint previews.
The [seventh study](INCREMENTAL.md) runs Thera's language server and compares incremental editor behavior.
The [eighth study](WORKSPACE.md) compares diagnostic pulls, retained project work and reference pages.
The [ninth study](DISCOVERY.md) exercises closed callers and compares byte edits, compact reports and evidence retrieval.
The [tenth study](SCALE.md) replays cross-file renames and measures repeated project lookups.
This directory is an opt-in experiment outside the official adapter matrix.
Use a trusted checkout, tools, fixtures and private SSD scratch on Darwin
arm64. The commands run local programs with the operator's permissions.
Review the upstream source and bootstrap before running them.

## Offline archive

Set `PY` to the absolute path of a Python 3.13 environment containing
`tiktoken==0.12.0`. Point `TIKTOKEN_CACHE_DIR` at a populated absolute
directory with the standard `cl100k_base` and `o200k_base` vocabularies.
[The corpus](corpus.py) checks both cache filenames and SHA-256 digests
before loading either encoder. Neither compiler is needed for this check.
Run each command separately from the SEMAPRAX repository root.

```sh
t=benchmarks/cross-language-v1/thera
"$PY" -I -B "$t/verify_archive.py"
"$PY" -I -B -m unittest discover -s "$t" -p test_compare.py -v
```

This re-counts source tokens, checks compiler, driver and artifact
identities against the saved evidence, recomputes draft costs and library
search pages, and compares all three observations per SEMAPRAX case
with independent expected outcomes. It cannot certify the provenance
of local files or replace live execution.

## Live comparison

The upstream input is [Thera f2e29db](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/README.md).
Use a separate Thera clone outside other Cargo workspaces. `TH`,
`SPX`, `SCRATCH` and `NODE` are absolute paths to that clone, a
trusted optimized SEMAPRAX executable, an existing private SSD directory
and Node. Use the dev checkout's own runtime directory. The driver
selects `runtime/target/release/thera-rt` there for SDK resolution.
Cache the locked Cargo dependencies in advance. No dependency fetch or
model call occurs in the comparison. Keep the two checkouts stable.

```sh
export TMPDIR="$SCRATCH" CARGO_BUILD_JOBS=1
test "$(git -C "$TH" rev-parse HEAD)" = f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592
git -C "$TH" status --short
(cd "$TH/runtime" && cargo build --offline --locked --release -j 1 --target-dir "$TH/runtime/target")
rt="$TH/runtime/target/release/thera-rt"
fe="$SCRATCH/frontend.thera-bc"
(cd "$TH" && "$rt" bootstrap/frontend.thera-bc emit pkgs/cli/main.thera "$fe")
(cd "$TH" && "$rt" "$fe" emit pkgs/cli/main.thera "$SCRATCH/rebuilt.thera-bc")
cmp "$fe" "$SCRATCH/rebuilt.thera-bc"
cmp "$fe" "$TH/bootstrap/frontend.thera-bc"
```

The recorded runtime used installed Homebrew rustc 1.98.0. Upstream
pins 1.100.0. To separate a nested checkout from the enclosing workspace,
the recorded build copied the unchanged runtime into a scratch Cargo
workspace with `members = ["thera/runtime"]`, resolver 3 and the original
lockfile at its root. It used the default release profile there. Upstream's
standalone release profile sets thin LTO, stripping and one codegen unit.
No runtime speed claim depends on those options. The SEMAPRAX executable
is the prior [optimized comparison build](../vera/STARTUP.md) also used
for the library study. The benchmark pins the supplied executable bytes.
It does not rebuild or attest the current compiler source tree.

```sh
set -- --compiler "$SPX" --scratch "$SCRATCH"
"$PY" -I -B "$t/compare.py" "$@" --thera "$TH" --frontend "$fe" \
  --clang /usr/bin/clang --node "$NODE" > "$SCRATCH/observed.json"
"$PY" -I -B "$t/compare.py" "$@" --thera "$TH" --frontend "$fe" \
  --clang /usr/bin/clang --node "$NODE" --verify "$SCRATCH/observed.json" > "$SCRATCH/replay.json"
cmp "$SCRATCH/observed.json" "$SCRATCH/replay.json"
"$PY" -I -B "$t/drafts.py" "$@" > "$SCRATCH/drafts.json"
"$PY" -I -B "$t/drafts.py" "$@" --verify "$SCRATCH/drafts.json" > "$SCRATCH/draft-replay.json"
cmp "$SCRATCH/drafts.json" "$SCRATCH/draft-replay.json"
```

A new compiler, runtime, linker or SDK may change artifact digests.
Compare a fresh run against its own repeat. The [local observations](observed.json)
and [draft results](drafts.json) retain the original identities.
[Library reproduction](../../../scripts/surface_audit/LIBRARY_SEARCH.md#byte-comparison)
uses the same SEMAPRAX executable.

The comparison pins source fixtures, frontend bytes, SDK and CLI source
trees, and the upstream expected failure. A future corrected upstream
result requires a new baseline. Errors and missing engines fail the run.
Only an exact optional replay writes a verified report. The native
and Wasm checks use [the existing execution helpers](../../../scripts/verification_audit/BACKENDS.md)
on the pinned fixtures. They compare the signed i64 result or contract
phase. They do not prove equivalence of arbitrary programs or identical
failure frames. Native toolchains, the OS, transitive libraries and
stable files during each run are trusted.

See the [fifth study](REPAIRS.md) for verified name edits, compact JSON and executable documentation examples.

## Thera XI

Reuse the pinned tools, offline token cache and absolute paths above.
Build the SEMAPRAX CLI containing `fmt --compact`. Run each comparison
separately. The timing stream is an observation from one host.

```sh
"$PY" -I -B "$t/canonical.py" --compiler "$SPX" --scratch "$SCRATCH" > "$SCRATCH/canonical.json"
"$PY" -I -B "$t/latency.py" --compiler "$SPX" --scratch "$SCRATCH" \
  --thera "$TH" --frontend "$fe" > "$SCRATCH/latency.json" 2> "$SCRATCH/latency-local-timing.json"
```

[Canonical costs](canonical.json) use the six original fixtures and the
six edited fixtures from the existing comparison. The driver checks
persistent identities, runs the compact output, then expands to the exact
original bytes. Thera's horizontal whitespace control comes from the pinned
[earlier comparison](compact.json).

[Protocol evidence](latency.json) records answers separately from the
[raw timing samples](latency-local-timing.json). Each trial starts a fresh
process per scenario and language. The two trials reverse launch order.
The first request includes startup and initialization. The next 16 measure
round trips. No aggregate speed ratio is valid for different answers.
See [interpretation and limits](../../../docs/THERA-PARITY-REVIEW.md).

## Project-session prewarm measurement

With an absolute trusted compiler and private scratch directory, run:

```sh
"$PY" -I -S -B "$t/project_prewarm.py" --compiler "$SPX" --scratch "$SCRATCH" \
  > "$SCRATCH/project-prewarm.json"
```

The runner alternates launch order for both modes on the same fixtures, checks
identical lookup evidence, and reports cold and 16 warm samples for each trial.
It needs no Thera executable. Timing is local evidence, not a general speed claim.
