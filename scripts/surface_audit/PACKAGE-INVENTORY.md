# Package inventory

Search the packages known to this checkout. The helper is read-only, works
offline and needs Python 3.11 or later.

```sh
tool=scripts/surface_audit/package_inventory.py
python3 -I -B "$tool" csv
python3 -I -B "$tool" --capability process.environment.read
python3 -I -B "$tool" json --target core-wasm --limit 20
python3 -I -B "$tool" --origin independent
```

To find an operation inside a package, use [library search](LIBRARY_SEARCH.md).

## Status

**No independent packages are registered.** The last command returns zero
matches. All current results are first-party standard library packages, which
do not count as adoption.

This covers the offline inventory part of #3993. The following remain open:

- opt-in packages from three independent maintainers
- a real transitive dependency across independent consumers
- install, lock, update, conflict, rollback and interruption trials
- resolver and reproducibility records on a tested compiler revision
- integration with #3984 and #3985

## Reading results

All query words must occur in the package name, its modules, maintainer or
capabilities. The word aliases are those of library search. Filters
intersect. `--capability none` selects packages that declare no capabilities
and omits those whose status is `unknown`. When `next` is not null, repeat
the command with `--offset <next>`. If the `inventory` digest changes between
pages, start again. Errors exit 2 with empty stdout.

Each reply counts distinct package names separately for `first-party`,
`independent`, `mirror`, `fixture` and `example`. Only `independent` feeds the
maintainer and consumer check totals.

First-party rows come from the [standard library catalog](../../std/catalog.json),
each package's `semaprax.toml` and the root `Cargo.toml`:

- `maintainer` is the owner in the repository URL.
- First-party capability names are the union of effects on declarations selected
  in the generated catalog; they do not describe omitted internal declarations
  or every possible consumer. `none` is limited to that catalog surface.
- `compiler` is this checkout's version. It does not record a test run.
- `manifest_sha256` covers the manifest only, not the package sources.
- `version` is null where the manifest has none.
- `last_consumer_check` and `maintenance` are null because no source records them.

## Registering a package

Add a record to [package-inventory.json](package-inventory.json) only when its
maintainer has explicitly agreed. Every field is required and unknown fields
are refused. The `record` function in the [tests](test_package_inventory.py)
shows the complete shape with synthetic values.

| Field | Rule |
| --- | --- |
| `origin` | `independent`, `mirror`, `fixture` or `example` |
| `source` | HTTPS repository, full 40-digit revision and archive SHA-256 |
| `compiler`, `version` | exact `major.minor.patch` |
| `targets` | sorted names already used by the catalog |
| `capabilities` | `declared` with sorted names, or `unknown` with none |
| `last_consumer_check` | null, or date, compiler revision, consumer and evidence for a successful run |
| `maintenance` | `active`, `maintenance-only` or `unmaintained` |
| `consent` | granting maintainer, scopes, pinned revision, evidence URL and dates |

Consent lasts at most 366 days and applies to one revision. `listing` is
always required. `exercise` is also required to record a consumer check, and that check must
fall within the recorded consent interval. Outside its dates a record is hidden and leaves every package count. Only the
number withheld is shown. To withdraw consent, delete the record.

One invalid record refuses the whole inventory. So does a repeated release, a
name claimed by another maintainer, repository or origin, or an archive digest
used twice. `std` names are reserved. The first-party maintainer and
repository cannot be marked independent.

## Limits

The helper checks the form and consistency of records. URLs must have ordinary
DNS labels and cannot encode path separators or dot segments. It does not fetch URLs,
verify archive bytes, authenticate consent or prove that two maintainer names
are different people. Review those before merging a record. A listing is not
an endorsement, a security review or a claim of compiler compatibility, and
it grants no authority. The helper does not resolve or install packages.

## Test

```sh
python3 -I -B -m unittest discover -s scripts/surface_audit -p test_package_inventory.py
```
