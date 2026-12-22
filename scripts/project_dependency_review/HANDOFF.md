# Verify a project and its vendored packages in another checkout

Use a handoff to check the same frozen files after a move. For a
deliberate change to the package graph, use the [two-project review](README.md)
instead.

This Python 3.11+ helper needs a trusted SEMAPRAX compiler, a stable
[Project Lock v1](../../docs/PROJECT-LOCK-V1.md) already present beside
`semaprax.toml`, and the complete named
[Subject-v3 closure](../../docs/PROJECT-DEPENDENCIES-V1.md). Supply absolute
canonical paths and private scratch outside the project. Run one command
at a time.

```sh
tool=scripts/project_dependency_review/handoff.py
python3 -I -B "$tool" --compiler "$SPX" --project "$ORIGINAL" \
  --scratch "$SSD_TMP" --full > "$SSD_TMP/handoff.json"
python3 -I -B "$tool" --compiler "$SPX" --project "$RELOCATED" \
  --scratch "$SSD_TMP" --verify "$SSD_TMP/handoff.json" --max-bytes 1024
```

The first command prints a full receipt. Keep it in a trusted location.
The second compares the original receipt byte for byte with a fresh one.
The checkout can move as a unit. Relative paths, source bytes, package files,
manifest, existing lock and compiler bytes must still agree. The receipt is
opaque input to verification. Only the operator selects files and tools.

## Read the result

Without `--full`, the result is UTF-8 JSON Lines. Each line ends in LF.

| Line | Ordered array fields |
| --- | --- |
| First | `semaprax.project-dependency-handoff-lines.v1`, SHA-256 of the entire full receipt including LF, subject count |
| Each subject | Package name, selected version, direct range or null, Subject-v3 envelope digest |

Dependencies precede consumers. If several packages are ready, the
lexicographically first name comes next. A shared package occupies one line.
The full receipt records every path from a root requirement to that package.
A direct root can also be another root’s transitive dependency.

The listing defaults to 1,024 bytes. `--full` defaults to 4 MiB. An explicit
`--max-bytes` limits the entire selected output including line endings, up to
4 MiB. A budget shortfall refuses the command without a partial result. To
verify later, save the full receipt. The listing omits raw hashes, paths and
transitive requirements.

## What verification covers

The helper compares the held lock with the exact bytes from `semaprax lock`
and repeats the compiler rendering and project reads. It rechecks the
compiler and the on-disk lock. A successful
`semaprax.project-dependency-handoff.v1` document has `authority` set to
`none`, the compiler hash and a `project` snapshot. The snapshot binds the
lock, program root, interface, package, capabilities, targets, raw manifest
and declared source hashes, direct requirements and named subjects. Each
subject carries its exact file hash, envelope digest, checked source path,
dependencies, direct range and paths. A valid replacement at the same
version with a newly generated lock still fails replay of an old receipt.

The [review input limits](README.md) apply, including at most four subjects
and 16 source files. The existing lock may be at most 1 MiB. Every direct
dependency must name a supplied subject, including declarations that an
ordinary project could leave unlinked. Missing edges, cycles, unreachable
subjects, stale locks, symlinks in project inputs or receipts, and mismatched
evidence refuse the operation. Refusals report a reason on stderr and exit 1.
Command-line usage errors exit 2.

This helper neither fetches packages nor edits projects. It checks the
declared SEMAPRAX files. It cannot certify undeclared files, host dependencies,
runtime behavior, trust in the original receipt, or transient changes restored
between reads. It grants no build or execution authority.

## Focused replay

Use the [real subject helper setup](README.md#replay-with-real-supplied-packages)
and run the following command separately. The live test creates its own
temporary diamond project, relocates it, and tries a replacement at the
same version. Without both environment variables the live case is skipped.

```sh
TMPDIR="$SSD_TMP" SPX="$SPX" SPX_SUBJECT_HELPER="$SSD_TMP/subject_fixture" \
  python3 -I -B -m unittest discover -s scripts/project_dependency_review -p test_handoff.py -v
```
