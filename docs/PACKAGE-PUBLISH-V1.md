# Publish a source package locally

Audience: package authors and operators of a private package store.

Status: local host script with a focused fixture. No public registry is
deployed, and nothing here is signed. Hosted operation remains open in
[#3825](https://github.com/wavect/semaprax/issues/3825).

[`scripts/package-publish.py`](../scripts/package-publish.py) adds the author
side of the [source catalog](PACKAGE-SOURCE-CATALOG-V1.md). It authorizes a
namespace, runs the package's checks, records an immutable version and emits
a catalog that `semaprax package install` accepts. It needs Python 3.10 or
later on Linux or macOS and an explicit compiler path.

## Create a store

The operator grants each namespace to the SHA-256 digest of a credential
file. The author keeps the file, with mode 0600. Create both in a directory
that only you can write.

```sh
(umask 077; head -c 32 /dev/urandom > acme.token)
TOKEN=$(shasum -a 256 acme.token | cut -d ' ' -f 1)
python3 -IB scripts/package-publish.py init --store store --grant "acme=sha256:$TOKEN"
```

A grant for `acme` covers `acme` and every name below `acme.`. It does not
cover `acmetools`. Grants cannot overlap, and `std` is reserved.

## Inspect a package before publication

For one self-contained source package, run either command from the repository
root. The first prints a review for people. The second emits JSON for tools.
Neither needs a credential, store or working C toolchain.

```sh
python3 -IB scripts/package-publish.py quality --compiler "$SPX" --source math.spx --target native
"$SPX" package quality math.spx --target wasm --json
```

The Python command also accepts `--json`. A successful inspection returns
exit code zero even when it finds a blocker. Read `decision` in
`semaprax.package-quality.v1`. A source or inspection error exits nonzero
without a usable decision. The report binds the exact input SHA-256, canonical
revision, package name and requested target. Byte ranges are zero-based and
end-exclusive in the supplied source. The logical filename is `package.spx`.

| Decision | Meaning |
| --- | --- |
| `refuse` | The selected build emitter rejected the program. |
| `unavailable` | Evidence is incomplete. Examples include an unproven projection, omitted sites, no admitted export, or an emitter that accepted only a subset while other declarations were refused. |
| `warn` | The compiler found a possible growing copy with otherwise available evidence. |
| `pass` | Both target checks admitted the program, the export inventory is proven and no checked prepend site was found. |

The [package projection](PACKAGE-REPORT-V2.md) and
[emitter explanation](BACKEND-BLOCKERS-V1.md) are separate observations.
`native` requests C11 and `wasm` requests Core Wasm. Neither inspects the final
consumer's Web export restrictions, host imports, linker or deployment.
For example, a scalar Web consumer can call a helper that
[builds text locally](WASM-SCALAR-EXPORTS-V1.md#local-text-builders) and returns
its length. A helper taking or returning text still fails with `SPX-W115`.
Check the linked project to see which signatures its consumer can use.
The report grants no capabilities and runs no package test or entry point.

`groups` counts reported refusals by diagnostic code. `blockers` preserves
the emitter's locations and entry paths. `first_blockers` lists one shortest
path from each affected admitted export to a reported declaration refusal,
following direct calls in checked bodies and contracts. A module-level
refusal has no invented declaration path. Dynamic calls and closure bodies
can hide paths. The report budgets 256 KiB of path IDs, 1 MiB for the
emitter explanation, 64 warning sites and 2 MiB for the whole JSON object.
Check the three `omitted_*` counts.

The [prepend check](LINT-V1.md#repeated-text-prepends) tracks resolved bindings
through loops and direct recursion. It cannot infer trip counts. A bounded
prepend can be intentional and a quiet report does not establish linear
cost. See [the paired measurements](../benchmarks/cross-language-v1/ailang/prepends/README.md#package-quality-check).

To require a pass, append `--quality-target native` or
`--quality-target wasm` to the publish command below. After authorization,
the publisher checks a private copy of the exact source bytes held for tests
and publication. A non-pass or inspection error stops before tests or store
changes, even on a retry. The ordinary publication tests still run for a new
release after a pass. Existing releases and receipts are unchanged.


## Publish

The package name is the source file's module name. The file needs at least one
[`test_` case](PROJECT-TEST-CASES-V1.md) or law.

```sh
python3 -IB scripts/package-publish.py publish --store store \
  --compiler /absolute/path/to/semaprax --token-file acme.token \
  --package acme.math --version 1.0.0 --source math.spx
```

The script copies the source to private scratch and runs `semaprax test`,
`package subject` and a one-entry `package catalog` on that copy. A compile
error, a failed test, a contract violated during a test or a missing test
stops publication. So does a module name that differs from `--package`. The
store is unchanged after any of these.

| Repeated request | Result |
| --- | --- |
| Same version and source | `already-published` with the original record. Safe to retry after a lost reply. |
| Same version, other source | Refused. Use a new version. |
| Revoked version | Refused, even with the original source. |

Publishing the release record without replacement is the commit. An attempt
that stops earlier can leave an unused object, which a retry reuses. Publication
requires hard links within the store filesystem.

## Publish a locked library

Use `publish-project` for a pure scalar library that imports functions from
one to three self-contained packages already released in the same store.
The package name must equal the entry module. Supply a package version, a
canonical entry source and one canonical test module with a named test.
List the same function IDs in the entry's `export v1` block and the manifest's
`[exports]` web list. Import and use each direct dependency in the entry.
Keep credentials, unrelated files and scratch outside the project.

Install the dependencies into the producer and verify its lock. With the
example grant above, review an existing library named `acme.stats` as follows.

```sh
"$SPX" lock stats --verify
"$SPX" package subject --project stats > stats.subject.json
python3 -IB scripts/package-publish.py publish-project --store store \
  --compiler "$SPX" --token-file acme.token --package acme.stats \
  --version 1.0.0 --project stats
```

The subject command only inspects locked inputs. The publisher also runs the
author tests and replays a catalog with the exact dependency objects. Review
the reported ranges, selected objects, minimum compiler, targets and empty
capabilities. Repeat the last command with `--approve sha256:…` using the
returned `review` value. For a new release this repeats the checks and binds
the decision to the project tree, compiler digest, namespace, coordinate and
release contents. An identical published tree returns its stored receipt.
Publish a new library version to change a tested dependency.

**Both source modules, including tests, and all input subjects are distributed.**
The [Subject-v5 rules](OFFLINE-SEMANTIC-PACKAGE-LOCK-V3.md#subject-v5-locked-producers)
exclude nested producers, test dependencies, dependency policy, Rust bindings,
effects and host authority. The ordinary snapshot and install commands follow.

## Release a catalog and install

```sh
now=$(date +%s)
python3 -IB scripts/package-publish.py snapshot --store store \
  --compiler /absolute/path/to/semaprax --out catalog \
  --issued "$now" --expires "$((now + 86400))"
```

Give consumers the `catalog` directory and, through a separate trusted
channel, the printed `pin`. They follow
[find and install](PACKAGE-SOURCE-CATALOG-V1.md#find-and-install) and need
neither the store nor a credential.

## Revoke

```sh
python3 -IB scripts/package-publish.py revoke --store store \
  --token-file acme.token --package acme.math --version 1.0.0 \
  --reason "wrong rounding"
```

Revocation is permanent. Later snapshots omit the version. Run `snapshot`
with a new output directory and distribute the new pin. An older pin still
installs the version until that catalog expires, so choose a short window.
Existing installations keep working and receive no notice.

## Limits

- The credential check guards against mistakes between cooperating authors.
  Anyone who can write the store directory can bypass it. A hosted service
  would have to enforce it at its own boundary. The store, its ancestors and
  scratch must be trusted against concurrent modification for the entire
  operation; link and ownership checks do not isolate a same-user writer.
  The store and its three subdirectories must be owned and not group- or
  world-writable. To change a grant, create a new store.
- Records are unsigned. The pin authenticates a catalog's bytes. It does not
  prove who published them. [Registry v3](PACKAGE-REGISTRY-HOST-V2.md) is a
  separate signed route that this script does not use.
- Tests show only the cases they run. Publication does not prove contracts or
  measure coverage.
- Single-file `publish` includes the source tests and has no dependencies.
  For `publish-project`, the combined sources and input objects and the final
  encoded subject must each fit 4 MiB. Replay limits may reduce this further.
- Source is limited to 4 MiB and a subject to 16 MiB. A snapshot holds 1 to 64
  unrevoked releases.
- The compiler you select is trusted. Its digest is recorded as information.

## Focused check

```sh
SPX=/absolute/path/to/semaprax TMPDIR=/absolute/scratch python3 -IB scripts/test-package-publish.py -v
SPX=/absolute/path/to/semaprax TMPDIR=/absolute/scratch python3 -IB scripts/test-package-project.py -v
```

The project fixture publishes two libraries over the same package, verifies
the consumer after deleting the catalog and checks refusals and stale reviews.
The single-file fixture creates random credentials in scratch. It covers refused
publications, retry, a changed version, a simulated stop before the commit
and revocation. The consumer then installs from copied catalogs after all
producer state is deleted, and runs with the catalogs deleted too. This is
local evidence. The separate [loopback TLS test](PACKAGE-SOURCE-CATALOG-V1.md#focused-check)
covers HTTPS transport. Neither is evidence of a hosted service.
