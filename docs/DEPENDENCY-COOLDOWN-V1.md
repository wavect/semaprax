# Dependency Cooldown v1

Status: implemented, with local tests; no hosted evidence yet.

Audience: people and agents that choose dependencies for a `semaprax.toml`
project, and operators of a package registry.

Attacks through a freshly published package are usually found within days. A
cooldown refuses a version until it has been public for a minimum time. The
compiler reads no clock and contacts no network: the publication dates come from
a file, and the day of the resolution is an argument.

## Policy

Put the table after `[dependencies]` in the
[manifest](PACKAGE-MANIFEST-V1.md):

```toml
[dependency-policy]
minimum-age-days = 7
allow-young = ["acme.math@1.2.1: fixes a crash we hit, reviewed on 2026-12-20"]
```

`minimum-age-days` is a whole number from 1 to 3650. `allow-young` is optional.
Each entry accepts one exact version, and its reason is required. Toolchains
without this table refuse the manifest with `SPX-J120`.

## Resolve

```sh
semaprax resolve semaprax.toml --target native64 --cache cache \
  --index index.json --as-of 2026-12-23 --write
semaprax resolve semaprax.toml --target native64 --cache cache \
  --index index.json --verify
```

The policy applies to every selected version, direct or transitive. The age is
the number of whole days from the publication date to the as-of date. A version
is accepted on the day its age reaches the minimum.

`resolve` refuses, with `SPX-J129` at the `minimum-age-days` line:

- a version that is too young. The message gives the package, version, age and
  minimum, and the `allow-young` entry that would accept it. `resolve` does not
  select an older version instead; narrow the range to do that.
- a version without a date in the index, even with an exception
- a version published after the as-of date, even with an exception
- a cached subject whose bytes are not those that the index dates
- a missing `--index` or `--as-of`

Bundled `std.*` packages are part of the compiler and have no publication date.
Under a policy, `resolve` leaves them out.

`--verify` takes the day from the pin when `--as-of` is absent, so a replay gives
the same answer on any later day.

## Project commands

`check`, `run`, `test`, `build` and every other command that loads the Project
read no clock and no index, so they do not judge ages. When the manifest has a
policy and `[dependency-sources]`, they require the decision of `resolve`
instead: a pin beside the manifest for each target in `[targets] matrix`, or for
both targets without that table. They refuse with `SPX-J129` at the
`minimum-age-days` line, and give the `resolve` command to run, when

- a pin is absent, or its digest does not match its content
- it records another `minimum-age-days` or other `allow-young` entries
- it is for another target
- its versions, or the bytes of one, are not exactly those in
  `[dependency-sources]`
- the pins of two targets have a different index digest or as-of date

The pins are held and checked again after the operation, as the subjects are.
A Project whose only dependencies are bundled needs no pin.

## Recorded resolution

With a policy, `resolve` prints and pins one line of JSON with the schema
`semaprax.dependency-cooldown-resolution.v1`. It has `schema`, `digest`, `bytes`
and `payload`. The payload has:

| Field | Content |
| --- | --- |
| `schema` | The same schema |
| `policy` | `minimum_age_days`, and `allow_young` with `package`, `version` and `reason` |
| `as_of` | The day used |
| `index_digest` | The digest of the publication index |
| `selected` | For each version: `package`, `version`, `content_digest`, `published`, `age_days`, and the reason in `allowed_young` or `null` |
| `resolution` | The unchanged [Resolver v2](OFFLINE-PACKAGE-RESOLVER-V2.md) evidence |

`--max-bytes` limits the resolver evidence and also this whole document. Without
a policy, `resolve` prints the resolver evidence alone, as before.

## Publication index

The registry documents v1, v2 and v3 record no time, and their closed schemas do
not admit a new field. The dates are therefore a separate document with the
schema `semaprax.package-registry-publication-index.v1`. The operator makes it
from a [registry document](PACKAGE-REGISTRY-SNAPSHOT-V1.md):

```sh
semaprax registry index registry.json \
  --published acme.math@1.2.1=2026-12-20 > index.json
```

The document has `schema`, `digest`, `bytes` and `payload`. The payload has the
schema, the `snapshot_digest` of the registry, and `entries` sorted by package
and version. Each entry has `package`, `version`, the registry's
`content_digest`, and `published` as `YYYY-MM-DD`. A version may be left out; a
policy then refuses it.

A reader computes the digest again and requires the canonical bytes, with at most
one final newline. A changed date is refused with `SPX-PKR608`. Unknown fields
and malformed dates are `SPX-PKR613`. The limits are 256 entries and 1 MiB.

## What this does not show

- The index and the pin have a digest, not a signature. Someone who can replace
  the whole file can give any date. Take the index from the registry operator
  over a channel you trust, compare its digest, and review changes to a pin.
- A wrong `--as-of` cannot be detected, because no clock is read. Review the
  recorded day when you review a pin.
- Project commands trust the dates in the pin. Run `resolve --verify` with the
  index in continuous integration to check them again.
- [Project Lock v1](PROJECT-LOCK-V1.md) covers the policy only through the digest
  of the manifest. It records no as-of date; the pin does.
- `package resolve` and `registry lock` read no manifest, so no policy applies.

## What signing the index would take

Signing is not implemented. The Ed25519 roles, thresholds, expiry and rollback
checks of [Registry Trust v1](PACKAGE-REGISTRY-TRUST-V1.md) already exist, but
their signed documents cover registry snapshots and artifacts, not this index. A
signed index needs:

1. A new version of the trust snapshot document that names the digest and length
   of the index beside the registry snapshot, so that the two cannot be mixed.
2. A root key that the user installed separately, and the stored checkpoint, as
   inputs of `resolve`. A key that comes with the index proves nothing.
3. A rule that a published date never changes between two accepted indexes, so
   that a later index cannot make a version look older.
4. The digest of the accepted trust document in the pin.

A signature would show who stated a date. It would not show that the date is
right.

## Tests

[`tests/project/dependency_cooldown_v1.rs`](../tests/project/dependency_cooldown_v1.rs)
covers the boundary day, exceptions, missing and changed dates, replay, review
and the pins that Project commands require.
