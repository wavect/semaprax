# Checked Project dependency review

Compare two explicitly supplied Project snapshots using the same trusted
absolute SEMAPRAX compiler. This helper reads the caller's projects. It does
not resolve a registry, download, write a lock, or modify either project.
Projects must use the admitted `semaprax.manifest.v1` table layout and be
absolute canonical directories. Use an existing SSD scratch directory.

```sh
python3 -I -B scripts/project_dependency_review/review.py \
  --compiler "$SPX" --before "$OLD_PROJECT" --after "$NEW_PROJECT" \
  --scratch "$SSD_TMP" --full > "$SSD_TMP/dependency-review.json"
python3 -I -B scripts/project_dependency_review/review.py \
  --compiler "$SPX" --before "$OLD_PROJECT" --after "$NEW_PROJECT" \
  --scratch "$SSD_TMP" --verify "$SSD_TMP/dependency-review.json" --max-bytes 8192
python3 -I -B scripts/project_dependency_review/measure.py \
  --compiler "$SPX" --before "$OLD_PROJECT" --after "$NEW_PROJECT" \
  --scratch "$SSD_TMP" --max-bytes 8192
python3 -I -B -m unittest discover -s scripts/project_dependency_review -p test_review.py
```

Each side runs `semaprax lock` against the live Project, verifies the canonical
Project Lock v1 envelope, compares its direct declared name/range rows with the
held manifest, checks the exact source inventory including digest-derived paths for linked subjects, and repeats all reads and lock
rendering. Both complete snapshots are repeated again before return. Candidate
or baseline rejection is a refusal, never an empty compatible result. Compiler
and file bytes are rechecked. The trusted compiler and stable filesystem are
assumptions, and transient edit-and-restore races are not prevented.

The full receipt records exact manifest and declared source byte hashes,
compiler-rendered lock and project root, direct dependency rows, capabilities
and targets. It also lists each explicit `[dependency-sources]` subject name,
path, version, envelope digest, raw digest, and its declared dependency rows.
The ordinary Project compiler check must accept the complete supplied closure.
The helper does not implement its own resolver or claim the Project Lock itself
enumerates these subject coordinates. It reports direct dependency range changes
and subject identity/bytes changes separately. A direct declared dependency
without a supplied subject is not presented as an authenticated ordinary
subject. Whole `package` comparison includes the manifest digest. It can change
without a package name/version change.

This scope is limited to the held manifest, declared source files and explicit
subject files. Per-file cap is 2 MiB, total held input 8 MiB, at most 16 source
files and four supplied subjects. Symlink components, noncanonical paths,
escapes, duplicate paths/JSON keys and oversized inputs refuse. Nonstandard
profiles, hidden or external host build dependencies, registry state, runtime
behavior and compatibility are outside this helper. An unchanged direct range
is not proof of an unchanged selected subject. An unchanged interface is not
proof of behavioral compatibility. No report authorizes edits or publication.

`--full` emits the complete bound receipt. By default whole change rows are
paged with a byte limit including LF. A continuation binds the full receipt.
Pass it via `--after-cursor`. Stale/invalid cursors and a budget too small for
one whole row refuse. `--verify` re-runs both live projects and compares only an
exact full receipt before rendering. The page measurement tool reassembles all
pages and reports actual response byte lengths and their sum. It is not a
model-token, billing, CPU-time or agent-performance measurement.

## Replay with real supplied packages

Use the trusted compiler's matching Rust library and dependency directory.
The real-package test requires both environment variables below. Without
them the synthetic cases still run.

```sh
rustc --edition=2021 scripts/project_dependency_review/subject_fixture.rs \
  --extern semaprax="$RLIB" -L dependency="$DEPS" -o "$SSD_TMP/subject_fixture"
SPX="$SPX" SPX_SUBJECT_HELPER="$SSD_TMP/subject_fixture" \
  python3 -I -B -m unittest discover -s scripts/project_dependency_review -p test_review.py
```

The fixture generates two independently checked Subject-v3 envelopes for
`acme.vec` 1.0.0. Changing the return value from 1 to 2 under `^1.0.0`
changed the subject bytes and program root while the root interface, manifest
and consumer sources stayed fixed. The [local measurement](local.json) records
4,030 bytes for the receipt and 1,467 for its single change page under a 2,048
byte budget. A separate range-only run with `=1.0.0` yielded one declaration
change. The tests also combine both changes, reject an unsatisfied `^2.0.0`
and refuse a malformed subject. Neither the fixture binary nor generated
package files belong in Git.
