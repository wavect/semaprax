# Package advisories v1

Status: local implementation for 64-bit Linux and Apple hosts. The
[focused check](#focused-check) is its executable gate. No registry, intake
address, advisory service or production key is operated by this repository.

Audience: package publishers, registry operators and consumers of locked
source packages.

An advisory feed says which exact versions a publisher has reviewed and which
of them are affected or withdrawn. `package audit` checks every direct and
transitive entry of an existing lock against such feeds without network access.

## Audit a lock

Keep one private directory per registry:

| File | Content |
| --- | --- |
| `root.json` | The [trust root](PACKAGE-REGISTRY-TRUST-V1.md#independently-installed-root), obtained independently of any feed. |
| `advisories-ROLE.json` | The latest feed of one publisher role. Leave it out if you have none. |
| `checkpoint.json` | The checkpoint from your last accepted audit. |

```sh
semaprax package audit consumer --advisories trust --root-pin "$ROOT_PIN" --at "$now" --first-use
```

Use `--first-use` only when no checkpoint has ever existed. Save the
`checkpoint` string of an accepted report as the exact bytes of
`checkpoint.json`, without a final newline. Later audits and gates require it.
Never use `--first-use` to replace a lost checkpoint, because that permits replay
of an older feed. The command writes no file.

The report (`semaprax.package-audit.v1`) has one row per locked package, with
`scope` (`production` or `test`) and `direct`. `lock` is the SHA-256 of the
lock file. The lock must verify against the current project.

| Exit | `status` | Meaning |
| --- | --- | --- |
| 0 | `clear` | Every version was reviewed in a fresh feed and none is affected or withdrawn. |
| 1 | no report | Invalid input, for example a wrong pin, a forged or rolled-back feed or a stale lock. |
| 3 | `affected` | At least one version is affected or withdrawn. Other rows can still be unknown. |
| 4 | `unknown` | No known problem, but metadata is stale or absent for at least one version. |

Row `metadata` is `fresh`, `stale` or `absent`. A version missing from the
feed's `coverage` is absent. An expired feed can still report a withdrawal. It
can never clear a version.

## Policy for withdrawn versions

| Situation | Behavior |
| --- | --- |
| Existing lock | Ordinary project commands keep working and nothing is rewritten. The audit reports the version. |
| `package install` with a gate | Refused unless every selected version is clear. The resolver does not look for another version. |
| `package update` with a gate | Each newly selected version must be clear. Versions already in the lock can stay. They appear under `advisories` in the plan, which the review digest covers. |
| `install` or `update` without a gate | Advisories are not consulted. `advisories` is null in the result. |

Add the gate after the catalog options, and before `--approve`:

```sh
semaprax package update consumer vendor.base@1.1.0 --out fixed \
  --directory catalog --pin "$PIN" --at "$now" \
  --advisories trust --root-pin "$ROOT_PIN"
```

Review the plan, then repeat with `--approve` as described in
[Review a package update](PACKAGE-SOURCE-CATALOG-V1.md#review-a-package-update).
To fix a transitive package, select it directly. It becomes an exact root.
Both commands write only a fresh directory, so a failed remediation leaves
the previous project and lock unchanged. There is no override for a newly
selected withdrawn version. Omitting the gate is a visible decision.

## Publish a feed

Write `body.json` with exactly two arrays:

```json
{
  "coverage": ["vendor.base@1.0.0", "vendor.base@1.1.0"],
  "advisories": [
    {
      "id": "vendor-2027-1",
      "package": "vendor.base",
      "versions": ["1.0.0"],
      "state": "withdrawn",
      "category": "security",
      "supersedes": null,
      "replacement": "1.1.0"
    }
  ]
}
```

```sh
python3 -IB scripts/package-advisory.py prepare --root root.json --role vendor \
  --version 2 --issued "$now" --expires "$((now + 604800))" --body body.json --out message
openssl pkeyutl -sign -rawin -inkey "$KEY" -in message -out signature
python3 -IB scripts/package-advisory.py assemble --root root.json --message message \
  --signature "$PUBLIC_HEX" signature --out advisories-vendor.json
```

Any Ed25519 signer works. The script never reads a private key, and it does
not verify signatures. Audit the assembled feed before distributing it.

- `coverage` and `versions` are in strict byte order. Every version named by
  an advisory is also covered.
- `state` is `affected`, `withdrawn` or `reinstated`. `category` is
  `security`, `integrity`, `ownership`, `defect` or `mistake`.
- `supersedes` names an earlier row for the same package in the same feed.
  Its exact version set must match; that row stops having effect. Keep it for history.
- `reinstated` must supersede a row with the same versions. It has no
  `replacement`.
- `replacement` is a covered version that no effective row condemns.

Each new feed replaces the whole previous one, so carry all rows forward and
increase `version`. Publish again before expiry, even if nothing changed.

### Wire and bounds

The envelope, canonical JSON, key thresholds and namespace delegation are those
of [Trust v1](PACKAGE-REGISTRY-TRUST-V1.md#signed-metadata). The schema is
`semaprax.package-advisory.v1`, and the signature domain is that string plus
NUL. The payload has `issued`, `coverage` and `advisories`. Registry metadata
and advisories cannot stand in for each other, although one role signs both.

A feed has at most 1 MiB, 256 covered versions, 256 advisories and 64 versions
per advisory. It is valid for at most 30 days. Refusals reuse `SPX-PKR621`
(shape), `SPX-PKR622` (signature or namespace) and `SPX-PKR623` (time,
rollback or root), printed after `SPX-J126`.

## Incident procedure

An operator who adopts this procedure names the people and the private channel
first. Vulnerabilities in SEMAPRAX itself follow the
[security policy](../SECURITY.md).

1. **Private intake.** Accept reports in a private channel with a named
   response owner and a deputy. Record the package, exact versions, subject
   digests and impact. Confirm receipt to the reporter.
2. **Triage.** The owner reproduces the report in isolation, picks a category and
   lists affected and unaffected versions. A reporter's claim alone does not
   withdraw a version.
3. **Maintainer notification.** Contact the maintainer through a previously
   verified channel, and agree on a publication time. If the maintainer is
   unreachable or may be compromised, the owner decides and records why.
4. **Ownership dispute.** Freeze changes to the delegation while both parties
   give evidence. Someone without a stake decides. A compromised or transferred
   publisher key is replaced by [root rotation](PACKAGE-REGISTRY-TRUST-V1.md#root-rotation).
   Distribute the new root pin independently. The new key then signs a feed with
   a higher version.
5. **Publication.** Prefer a fixed version first, then a feed that names it as
   `replacement`. Tell consumers to audit and update.
6. **Attribution.** Credit a reporter in the public text only with consent.
7. **Appeal.** A maintainer or reporter can appeal to someone who did not make
   the decision. The advisory stays in effect during the appeal.
8. **Recovery.** Correct a mistake with a `reinstated` row, never by deleting
   the original. Close the incident with a private review.

Feeds have no free-text field. Publish only an opaque `id`, and keep names,
reproduction steps and contact details in the private record. Diagnostics
contain package coordinates and fixed messages, not report contents.

## Limits

- A feed is its publisher's claim. `clear` means that no advisory is known. It
  does not mean that the code is safe.
- A publisher can omit or delete a row in a later feed. The checkpoint detects
  an older feed, not a missing row.
- The root, pin, time and checkpoint are trusted inputs. The command reads no
  clock, and it cannot detect a rolled-back checkpoint file.
- Only exact coordinates are matched. Rust dependencies and installed
  [package commands](PACKAGE-COMMANDS-V1.md) are not audited.
- The command does not replay root rotation. The operator installs the new root
  and its pin.
- Source catalogs, the signed registry yank status and the offline
  `resolve`, `add` and `lock` commands do not read advisories.

## Focused check

```sh
cargo test --locked -p semaprax --test offline_package package_advisory
```

It needs `python3`. The drill uses two publishers with separate throwaway test
keys and a consumer that sees only files. It covers absent, partial, clean,
forged, rolled-back and stale metadata, a withdrawn transitive version, a
refused install, a failed and a successful update, and recovery from a mistaken
withdrawal. Root rotation for a disputed publisher is not part of the drill.
