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

`--verify` takes the day from the pin when `--as-of` is absent, so a replay gives
the same answer on any later day.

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

- The index has a digest, not a signature. Someone who can replace the whole
  file can give any date. Take it from the registry operator over a channel you
  trust, and compare its digest.
- A wrong `--as-of` cannot be detected, because no clock is read. Review the
  recorded day when you review a pin.
- `check`, `build`, `run` and `test` do not apply the policy, also not to
  `[dependency-sources]`. Run `resolve --verify` in continuous integration.
- [Project Lock v1](PROJECT-LOCK-V1.md) covers the policy only through the digest
  of the manifest. It records no as-of date.
- `package resolve` and `registry lock` read no manifest, so no policy applies.

## Tests

[`tests/project/dependency_cooldown_v1.rs`](../tests/project/dependency_cooldown_v1.rs)
covers the boundary day, exceptions, missing and changed dates, replay and
review.
