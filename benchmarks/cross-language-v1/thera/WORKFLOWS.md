# Reproduce the third Thera study

Use the trusted Darwin arm64 checkout, separately built Thera runtime
and self-compiled frontend from the [first comparison](README.md).
The [second study](INSTALLED.md) describes the isolated SEMAPRAX test
profile. Build this revision with the focused `editor_buffer::sketch::`
filter in place of `editor_buffer_create`. Use the same environment
variables, private SSD scratch directory and offline encoder cache.
The commands execute local fixtures with operator permissions.
Run one command at a time from the repository root.

## Live comparison

```sh
t=benchmarks/cross-language-v1/thera
set -- --compiler "$SPX" --scratch "$SCRATCH" --thera "$TH" --frontend "$fe"
"$PY" -I -B "$t/workflows.py" "$@" > "$SCRATCH/workflows.json"
"$PY" -I -B "$t/workflows.py" "$@" --verify "$SCRATCH/workflows.json" > "$SCRATCH/repeat.json"
cmp "$SCRATCH/workflows.json" "$SCRATCH/repeat.json"
set -- "$@" --clang /usr/bin/clang --node "$NODE"
"$PY" -I -B "$t/compare.py" "$@" > "$SCRATCH/third.json"
"$PY" -I -B "$t/compare.py" "$@" --verify "$SCRATCH/third.json" > "$SCRATCH/paired.json"
cmp "$SCRATCH/third.json" "$SCRATCH/paired.json"
```

The [workflow driver](workflows.py) accepts only the digest-pinned
corpus and upstream source inventory. It runs each compact Thera input,
checks its formatted bytes and compares both SEMAPRAX creation routes
to the canonical sources. It checks a Thera directory containing exactly
six files, then changes the sixth function name without changing its
caller in both languages. The two checkers must report the affected file
or member. Three additional upstream probes capture output channels and
exit status before and after a single correction.

The [paired runner](compare.py) independently checks the canonical files
and observes interpreter, native and Wasm results. Tool digests can vary
on another build. Compare a local run to its own repeat. The [archived
workflows](workflows.json) and [paired observations](third.json) record
the tools used for the [study](../../../docs/THERA-WORKFLOW-REVIEW.md).

## Offline checks

With the Python 3.13 environment and cached `tiktoken==0.12.0` encodings
specified in the first comparison, run the following separately.

```sh
"$PY" -I -B -m unittest discover -s "$t" -p test_workflows.py -v
"$PY" -I -B -m unittest discover -s "$t" -p test_installed.py -v
"$PY" -I -B "$t/verify_archive.py"
```

The new checks independently reconstruct requests, length-prefixed
replies and both validation costs. They verify the failure and repair
inventory, compare tool bindings and check all expected outcomes. The
older checks still read their original receipts.
