# Windows checkout path audit

Status: development source reference for the checks described below.

Audience: contributors, tool authors and reviewers.

Run this read-only audit from a Git checkout to inspect its tracked path list.

```sh
git ls-files -z | python3 scripts/audit_checkout_paths.py
```

The input is a NUL-delimited stream of UTF-8 relative paths. The audit emits one deterministic `semaprax.checkout-paths.v1` JSON object and exits 0 for no findings, 1 for findings and 2 for a malformed or oversized stream. It accepts up to 32 MiB, 500,000 paths and 10,000 findings. Individual paths are limited to 16 KiB and 128 components. Prefix processing is capped at 64 MiB and serialized output at 8 MiB. Exceeding any limit produces an error without a partial inventory. The pipeline should use shell `pipefail` when the caller must detect a failed `git ls-files`.

It checks components for Windows reserved device names, forbidden characters, control characters, trailing spaces and periods, and case-insensitive file or directory collisions. Unicode case folding is a conservative approximation of Windows case handling and does not model every filesystem or normalization rule. Git index stages, symbolic links, path length limits, checkout configuration and untracked files require separate checks. Non-UTF-8 paths are refused. Findings describe path strings and do not prove that a checkout has run on Windows. The script does not read or alter file contents.

[Rattle issue #42](https://github.com/anthropics/rattle/issues/42) reports reserved names and forbidden characters stopping a Windows checkout. [PR #57](https://github.com/anthropics/rattle/pull/57) proposes portable storage names and line-ending protection. [Microsoft's naming guidance](https://learn.microsoft.com/en-us/windows/win32/fileio/naming-a-file) describes the Windows restrictions applied here.

The synthetic checks are `python3 scripts/test_audit_checkout_paths.py`.
