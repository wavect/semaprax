# Project Dependency Resolution v1

Status: implemented bounded read-only resolution; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md).
The caller supplies the local cache. This route contacts no registry, acquires or
builds no package, and performs no ACTIVE pivot or artifact publication.

Audience: people and agents building with `semaprax.toml`, package-tooling
authors, and compiler contributors.

`semaprax resolve` bridges a project's declared `[dependencies]`
([Package Manifest v1](PACKAGE-MANIFEST-V1.md)) to the offline
[Resolver v2](OFFLINE-PACKAGE-RESOLVER-V2.md): it reads a local
content-addressed cache of Semantic Package Subject-v3 or v4 envelopes, deterministically
selects one version per package that satisfies the manifest's ranges and their
transitive requirements, and prints the resolver's evidence, which embeds an
[Offline Semantic Lock v3](OFFLINE-SEMANTIC-PACKAGE-LOCK-V3.md). Reading the cache is an explicit effect of `resolve`; `check`, `build`, `run`,
and `test` never touch it. With a `[dependency-policy]` they read the
[pinned resolution](DEPENDENCY-COOLDOWN-V1.md#project-commands). A scalar project can vendor the selected complete
Subject-v3 or v4 closure under `[dependency-sources]`; ordinary Project routes then
independently replay and resolve those exact held files as specified by
[Project Dependencies v1](PROJECT-DEPENDENCIES-V1.md).

[Subject-v4 requirements](OFFLINE-SEMANTIC-PACKAGE-LOCK-V3.md#subject-v4-minimum-compiler)
apply to the full selected closure before writing or verifying a pin.
Review resolves both sides under the same rule. A selected future
requirement stops resolution with `SPX-J147` and leaves the pin intact.

## Command

```text
semaprax resolve <manifest> --target <native64|wasm32> --cache <dir> [--write|--verify] [--index <index.json>] [--as-of <YYYY-MM-DD>] [--max-bytes N]
semaprax resolve <manifest> --target <native64|wasm32> --cache <dir> --review <baseline-manifest> --baseline-cache <dir> [--baseline-index <index.json>] [--index <index.json>] [--as-of <YYYY-MM-DD>] [--strict] [--max-bytes N]
```

`resolve` parses the manifest without building the project, so it can resolve
`[dependencies]` that a build would reject. It uses those dependencies as root
requirements, `[capabilities]` as the allowed capabilities, and the selected
`--target`. It then loads the cache, runs the resolver, and prints evidence to
stdout by default. Resolve each target separately when the project's matrix
contains both. [Review a candidate resolution](#review-a-candidate-resolution)
to see which direct and transitive dependencies change before updating a pin.

The manifest `[dependencies]` supply 1 to 4 roots; a manifest that declares
none has nothing to resolve. `--target` must be `native64` or `wasm32`, and
must be within the manifest's `[targets] matrix` when one is declared.

A manifest with a `[dependency-policy]` table also needs `--index` and `--as-of`;
see [Dependency Cooldown v1](DEPENDENCY-COOLDOWN-V1.md). Without that table, both
options are refused and the output is unchanged.

## Content-addressed cache

The cache is a directory. Each package version is one file `<hex>.json` holding
a Subject-v3 or v4 envelope whose `digest` field is `sha256:<hex>`; the file name is
the subject's own digest, so the store is content-addressed and a misfiled or
tampered subject is rejected before resolution. `resolve` loads every `.json`
file (at most 64, the resolver's catalog bound), in digest order, so the result
does not depend on directory iteration order. Each subject is independently
replayed by the resolver; the file-name check adds integrity on top.

The cache is caller-populated. Placing subjects into it — from a registry, a
`fetch`, or a vendoring step — is an explicit action outside the compiler, in
keeping with the rule that registry access is never an implicit compiler
action. `semaprax fetch <cache-dir> <subject.json>...` ([Unified CLI v1](UNIFIED-CLI-V1.md))
is that explicit step over caller-named local subject files: it replays each
subject and files it by digest, with no registry, network, or version
selection. Its narrower `fetch --lock <lock.json> <cache-dir> <subject.json>...`
form requires the exact caller-supplied Lock-v3 bytes to replay the complete
supplied subject set before the CLI host files anything. It is a local
held-artifact/cache boundary, not a registry client or a trust decision. This
toolchain ships no `update` and no registry client.

## Determinism and authority

For one manifest and one cache, `resolve` prints byte-identical evidence on
every run. The evidence is the resolver's exact output: it binds the canonical
roots, target, allowed capabilities, catalog digest, selected coordinates, and
the embedded lock, and it independently replays every subject. The default
mode reads the named manifest and cache. No mode acquires packages, runs
builds, starts processes or contacts a registry. Only explicit `--write`
replaces the adjacent target pin, named `semaprax.resolution-<target>.json`.
Use `--verify` to require byte equality with that pin.

## Review a candidate resolution

The opt-in review has local evidence. The hosted release baseline above
covers the original resolver.

Retain the original manifest, target pin and cache. Place the new cache
and optionally the changed manifest in a separate directory. Run from
their common parent.

```sh
semaprax resolve new/semaprax.toml --target native64 --cache new/cache \
  --review old/semaprax.toml --baseline-cache old/cache --strict
```

The CLI regenerates the baseline from the old inputs and requires the
adjacent target pin to match every byte. Even a trailing newline invalidates
it. Supply the same `--max-bytes` as the original run because that budget
is part of the evidence. A valid baseline lets the CLI independently
resolve the candidate. Both sides use the same target and budget. All graph
facts come from regenerated evidence. The review reads no candidate pin
and writes nothing.

The single JSON line has schema `semaprax.resolution-review.v1`, target,
`authority` set to `none` and the following `status` values.

| Status | Meaning | Exit with `--strict` |
| --- | --- | --- |
| `unchanged` | Same catalog, lock, roots and allowed capabilities | 0 |
| `catalog_only` | Catalog digest changed but the selected graph, roots and capability policy stayed the same | 0 |
| `changed` | Selection, dependency edge, lock, root requirement or capability policy changed | 3 |

Omitting `--strict` returns the identical report and exits 0 on all three
outcomes. For example, adding a lower unused version can give `catalog_only`
while `--verify` on that cache still rejects the original pin. Review is
for prioritizing dependency changes. An exact release pin still requires
`--verify`.

- `before` and `after` contain the Resolver-v2 `resolution`, `catalog` and
  Lock-v3 `lock` digests. The report binds resolution inputs only. Unrelated
  edits to manifest text or project source can leave those digests unchanged.
- `roots` lists changed package ranges. `allowed_capabilities` gives the
  previous and next allowed lists when different, otherwise `null`.
- `selections` lists changed identities with `change` equal to `added`,
  `removed`, `upgrade`, `downgrade` or `replaced`. Versions compare numerically.
  A replacement preserves the version but changes the Subject-v3 digest.
  Each present side includes `version`, `subject` and `paths`. Each path
  runs from a declared root through dependencies to the selected package.
  The report gives one shortest path per reaching root, choosing the first
  by package bytes on ties. A direct root has a one-element path to itself.
- `dependency_policy` is present only when the two manifests have different
  [cooldown policies](DEPENDENCY-COOLDOWN-V1.md); it gives both, and the status
  is `changed`. The baseline replays with the day in its pin and `--baseline-index`.
- `edges` lists changed dependent and dependency pairs with the required
  range, dependent version and selected dependency version on each side.
  Package rows, root paths and dependent/dependency pairs use byte order.
  An absent side is `null`.

The report including LF must fit the smaller of 256 KiB and `--max-bytes`.
Resolver limits apply separately to each side. The two catalogs load
sequentially and each is subject to the 128 MiB cumulative subject limit.
Supply stable, caller-controlled snapshots for the duration of the command.
These reads cannot guarantee atomic visibility across directories or
certify registry provenance, compatibility or source behavior.

Combining review with `--write` or `--verify`, repeating options or
omitting either baseline argument is a usage error. Use `--strict` only
with review. Prefix paths starting with a dash with `./`.
A failed resolution, invalid baseline or oversized report
exits 1 with no report.

## Diagnostics

| Code | Meaning |
| --- | --- |
| `SPX-J126` | The manifest declares no dependencies, the target is outside the declared matrix, the cache is missing, oversized, unreadable, or holds a subject that is not content-addressed, the target pin is missing or stale during verification or review, or the review exceeds its output limit. |
| `SPX-J129` | The [dependency cooldown](DEPENDENCY-COOLDOWN-V1.md) refuses a selected version, or lacks its index or as-of date; or a Project command finds no matching pin. |
| resolver `SPX-PR6xx` | The requirements cannot be satisfied from the cache: a missing package, an unsatisfiable range, a cycle, or a bound exceeded. |

Usage errors exit with status 2 and a `semaprax resolve --help` hint. A bad
`--target` value is a usage error; a target outside the matrix is `SPX-J126`.

## Evidence and nonclaims

`tests/project.rs::dependency_resolution_v1` pins: transitive selection from a
three-subject cache where a caret range picks the higher version and pulls in
its dependency; byte-identical repeat runs; the empty-`[dependencies]`,
content-address-mismatch, target-outside-matrix, missing-cache, and bad-target
rejections; a declared target resolving; and the usage and scoped-help
contracts. Cache fixtures are built from committed example sources through the
same `package_report_v2` and `package_lock_v3` API the envelope resolver uses.
The [review regressions](../tests/project/dependency_resolution_v1.rs)
cover a shared transitive dependency across two roots, numeric upgrade and
downgrade, replacement at the same version, catalog-only drift, root and
capability changes, repeated runs and rejection of altered baseline bytes.

`resolve` does not acquire, download, cache, build, or execute any package,
contacts no registry, and makes no compatibility, provenance, license, or SBOM
claim. Those remain the subjects of the offline envelope specifications and the
reserved tables of [Package Manifest v1](PACKAGE-MANIFEST-V1.md).
