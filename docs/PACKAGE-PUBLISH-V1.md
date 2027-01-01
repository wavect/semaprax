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
- A release is one source file without package dependencies, as
  `package subject` produces. The tests in that file are part of the release.
- Source is limited to 4 MiB and a subject to 16 MiB. A snapshot holds 1 to 64
  unrevoked releases.
- The compiler you select is trusted. Its digest is recorded as information.

## Focused check

```sh
SPX=/absolute/path/to/semaprax TMPDIR=/absolute/scratch python3 -IB scripts/test-package-publish.py -v
```

The fixture creates random credentials in scratch. It covers refused
publications, retry, a changed version, a simulated stop before the commit
and revocation. The consumer then installs from copied catalogs after all
producer state is deleted, and runs with the catalogs deleted too. This is
local evidence. The separate [loopback TLS test](PACKAGE-SOURCE-CATALOG-V1.md#focused-check)
covers HTTPS transport. Neither is evidence of a hosted service.
