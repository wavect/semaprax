# Account for downstream applications

**Status: no independent consumers yet.** The committed
[corpus](downstream.json) has two first-party projects and zero external files.
All eight independent consumers requested in #3985 remain to be recruited.

The tool reads the corpus and any [application workload](APPLICATION-WORKLOAD.md)
reports you supply. It never opens project sources or the network.

```sh
python3 -IB scripts/verification_audit/downstream.py --as-of 2027-01-01 \
  --revision "$FULL_SHA" --report /absolute/path/to/report.json
```

Repeat `--report` for each project. All reports must use the same compiler
binary. Omit `--revision` and `--report` to list what is missing. Exit one
means a measured project had unexpected results. Exit two means the input was
refused. A shortfall in consumers is reported and does not change the exit code.

### Replay the bundled collection pipeline

From the repository root, check the [macOS run](pipeline-macos.json) against
the committed pins. The built-in workload uses its fixed descriptive name as
its ID. Its manifest, application and test fixture account for three inputs.
The base64url project stays visible as missing.

```sh
python3 -IB scripts/verification_audit/downstream.py --as-of 2027-01-01 \
  --revision 2727c64424452bb59cd35c727fd966d653e2634b \
  --report scripts/verification_audit/pipeline-macos.json
```

## Add a project

1. Ask the maintainer for permission to publish the fields below. Keep the
   proof yourself. The tool trusts the recorded status and cannot check it.
2. While waiting, or after a revocation, keep only `id`, `origin` and
   `consent.status` (`pending` or `revoked`). Other metadata is refused. Choose
   an `id` that does not reveal a private project.
3. Once approved, add the dates and the remaining fields. Approval lasts at
   most 366 days and ends on `expires_on`.
4. Run the workload privately with the entry's `id` as its `name`. Reports
   contain source paths, so do not commit them for external projects.

| Field | Meaning |
| --- | --- |
| `maintainer`, `license`, `domain` | Public handle, license identifier and short category |
| `revision` | Full project commit. First-party entries may use null. |
| `inclusion` | Short name of the rule used to select files |
| `targets`, `expected`, `expected_failures` | Supported targets, integer result and cases known to fail |
| `files` | SHA-256 pins grouped by origin, without paths |
| `locks` | Pins from `files` that are dependency locks. Empty means none recorded. |

This tool does not open locks. Use the [package inventory](PACKAGE-INVENTORY.md)
to check a lock against the packages that the measured project used.

## Read the result

Each project is `measured`, `missing`, `blocked` or `excluded`, with a reason.
Changed pins, results or compiler revisions make a report `stale-report`.
Unexpected results name the maintainer to contact.

File counts cover pinned inputs, including manifests. `declared` covers
eligible projects and `checked` covers measured ones. Identical bytes count
once. Bytes shared with first-party, vendored, generated or fixture files never
count as external, even if the project declaring that origin has no report.
A consumer counts toward the goal only when it is measured
and has unique external files. Several projects from one maintainer count once.

The roughly 2,050 AILANG files are a historical figure that includes its own
examples. The reported gap is the difference from external files checked here.
It does not compare quality or adoption.

## Limits

- The base64url pins come from the
  [base64url receipt](../../examples/base64url-project/paired.json). It does not
  record a project commit, so `revision` is null. No workload result for this
  example is committed.
- `refresh_owner` and `retention_days` are null until a maintainer decides them.
- Origins, maintainers and licenses are declarations. Distinct handles do not
  prove independence, and a trivial edit makes a copied file unique.
- Reports are unsigned and their compiler revision is supplied by the caller.
- Passed Wasm execution requires a passed build and a pinned Node executable.
  These checks establish report consistency, not independent authentication.
- Revocation affects later runs. Git history and published copies remain.

Run the focused tests with:

```sh
python3 -B -m unittest scripts/verification_audit/test_downstream.py
```
