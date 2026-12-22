# Review offline doctor results

Use `doctor.py` when a build host has already produced a
[doctor observation](../../docs/DOCTOR-PROBE-V1.md#tool-profiles-unchanged).
For diagnostics on source files use [batch triage](TRIAGE.md).
For built Core Wasm files use the [host interface reviewer](WASM_SURFACE.md).
To execute a trusted local web package see [public scalar batches](SCALAR_BATCH.md).

```sh
# SPX is a trusted compiler. The ordinary CLI currently returns 1 for an
# unavailable offline profile and still supplies a complete JSON report.
"$SPX" doctor --profile fixture-v1 --target all --json > "$SCRATCH/now.json" || test "$?" = 1
python3 -I -S -B scripts/target_review/doctor.py --lines --max-bytes 512 < "$SCRATCH/now.json"
cat "$SCRATCH/previous.json" "$SCRATCH/now.json" | python3 -I -S -B scripts/target_review/doctor.py --compare
```

Use Python 3.11 or later. Each input must be one LF-terminated UTF-8
`semaprax.doctor.v1` object, at most 65,536 bytes including LF. Use the
ordinary profile-aware CLI or a settled observation from the same
report policy. Host fixtures that omit the profile row are outside this
reader's scope. The reader checks the required rows and order, platform
facts, profile selector and status combination, and successful version
formats. A detail is at most 8,192 bytes without control characters.
Duplicate keys, unrecognized profile explanations, extra input and
inconsistent observations fail closed.

## Read the result

The default `semaprax.target-review.v1` JSON reports the source SHA-256
including LF, original target, overall status, profile and individual
targets. It carries no authority. `--lines` emits the target, status,
profile and digest followed by one line per requested role. The optional
`--max-bytes` accepts 1 through 4096 and includes final LF. The default
is 4096. An insufficient budget refuses the complete result.

| Target | Check |
| --- | --- |
| `native` | Clang version observation |
| `web` | Node 22 or newer |
| `contributor` (omit `--target`) | Rust 1.88 or newer |
| `all` | All three in the order above |

A role can be `ok`, `blocked` or `unobserved`. For `review-tool`, examine
the original failed check under the selected profile. For `provide-profile`,
ask the host operator for a profile identifier. For `check-profile`, check
offline provisioning for that selector. Neither unobserved status indicates
a missing executable. This command never looks up tools, reads paths from
input, installs software, or grants permission to run builds. Keep the
original records private. Output omits profile names, platform details,
tool paths and diagnostic messages. Digests can still correlate reports.

## Compare

`--compare` expects two records in chronological order with identical
SEMAPRAX version, OS, architecture, build kind, selector and requested
target. Matching selector text does not authenticate a profile. Reports
include the previous digest and status. Role changes are `newly-blocked`,
`recovered`, `observed`, `unobserved`, `version-drift`,
`observation-drift`, `failure-drift` or `unchanged`. An unobserved role
that becomes observable reports `observed` with its current status.
Version drift compares successful version text. A changed displayed
Clang path prefix before the first ` (` is reported as observation drift.
The composite display string may contain ambiguous parentheses.

Exit 0 means every requested check in the current record passed. Exit 1
means a required check failed, including an unavailable profile. Exit 2
means refusal, with one reason code on stderr and no result. JSON is
untrusted input. Structure and consistency checks cannot establish
authenticity, freshness, actual tool installation or host readiness.

```sh
SPX="$SPX" python3 -I -B -m unittest discover -s scripts/target_review -p test_doctor.py -v
```
