# Account for packages and their consumers

**Status: no packages listed yet.** The committed
[inventory](package-inventory.json) is empty. All three independent package
maintainers requested in #3993 remain to be recruited.

The tool connects each listed package to the
[downstream applications](DOWNSTREAM.md) that locked and ran it. It works
offline, runs nothing and installs nothing.

## Check a consumer

First run the consumer's [workload](APPLICATION-WORKLOAD.md). Its pinned files
must include `semaprax.lock` and every vendored package. In the corpus entry,
record the lock in `locks` and the packages under `vendored`. Then inspect the
same project and join the evidence:

```sh
"$SPX" package inspect "$PROJECT" --json > "$PRIVATE/inspect.json"
python3 -IB scripts/verification_audit/package_inventory.py --as-of 2027-01-01 \
  --revision "$FULL_SHA" --report "$PRIVATE/report.json" \
  --consumer "$CONSUMER_ID" "$PROJECT" "$PRIVATE/inspect.json"
```

Repeat `--report` and `--consumer` for each project. Use `--find TEXT` to
search IDs, names, maintainers, licenses, targets and capabilities. Searching
does not change the totals. With no evidence, `--as-of` alone lists the
inventory.

Exit one means a package record was contradicted or a workload had unexpected
results. Exit two means the input was refused.

## What is checked

`run` and `build` do not read the lock, so a passing workload does not show
which packages were locked. The tool refuses evidence unless:

- the lock is recorded in the corpus and was an input of the measured run
- the lock's digest matches its payload
- the inspection names that lock and project, and lists exactly its packages
- every package is reachable from a direct dependency
- the vendored file of each package still matches the measured run

A listed package is `contradicted` when a consumer's locked facts disagree
with its digest, capabilities, targets or minimum compiler. None of its uses
count until the record is fixed.

## Add a package

Ask the maintainer for permission to publish the fields below, and keep the
proof yourself. The [consent rules](DOWNSTREAM.md#add-a-project) are the same
as for applications. Until approval, keep only `id`, `origin` and
`consent.status`. Also tell each consumer that package totals are published.
With few consumers, a total can reveal who uses a package.

| Field | Meaning |
| --- | --- |
| `kind` | `package`, `mirror`, `fixture`, `example` or `standard-library` |
| `name`, `version`, `subject_digest` | Exact package, with the digest shown by `package inspect` |
| `maintainer`, `license` | Public handle and license identifier |
| `source`, `docs` | HTTPS repository with its full commit, and public documentation |
| `minimum_compiler`, `targets`, `capabilities` | Supported compiler, `native64` or `wasm32`, and required capabilities |
| `maintenance` | `active`, `fixes-only` or `unmaintained`, with the review date |

## Read the result

Only external entries of kind `package` count toward adoption. Consumers count
once per maintainer. A maintainer's own applications and applications made only
of copied files do not count. Packages absent from the inventory are counted as
`unlisted` and never named.

`last_successful_check` covers only the evidence supplied in this run. Reports
are undated, so it gives the compiler revision instead of a date.

## Limits

- Reports and inspections are unsigned. The checks show that they agree, not
  who produced them. Inspect with the same compiler that ran the workload.
- Joined program locks do not record which dependencies are direct. For those,
  that fact comes from the inspection alone.
- Source, documentation and license claims are not fetched or verified.
- Update, conflict and rollback outcomes are not recorded here.
  [`test-package-project.py`](../test-package-project.py) exercises updates and
  conflicts with first-party packages.

## Focused check

```sh
SPX=/absolute/path/to/semaprax TMPDIR=/absolute/scratch \
  python3 -B -m unittest scripts/verification_audit/test_package_inventory.py
```

Without `SPX`, the test of a real lock, inspection and workload is skipped.
That test needs `clang`.
