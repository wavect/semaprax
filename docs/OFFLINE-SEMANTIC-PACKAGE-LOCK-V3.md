# Offline Semantic Package Lock v3

Status: implemented bounded semantic lock; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md).
The package surface remains unpublished and unpromoted.

Audience: package-tool authors and compiler contributors.

Lock v3 proves one to four caller-supplied Semantic Package Subject-v3, v4 or v5
envelopes without gaining authority. Each subject authenticates an exact
Package Report-v2 envelope and a dependency list sorted strictly by package.
Requirements use only `=x.y.z`, `~x.y.z`, or `^x.y.z`, with canonical `u32`
decimal components.

The lock admits one selected version per package identity. It independently
replays every subject and report, proves that each selected dependency version
satisfies its authenticated range, rejects missing identities and cycles, and
renders dependency-first package order. Edges bind the original requirement,
the selected coordinate, and the dependent coordinate. Capability closure and
the `available` / `unavailable` / `unproven` target lattice are unchanged from
Lock v2.

Frozen bounds are four packages, 17 MiB per subject, 64 MiB total subject
bytes, 64 dependencies per package, 256 edges, depth 32, 256 capabilities, and
a 16 MiB envelope. Diagnostics occupy `SPX-PL601` through `SPX-PL607`.

## Wire and replay

Schemas are `semaprax.offline-semantic-package-subject.v3` and
`semaprax.offline-semantic-package-lock.v3`. Each digest uses its exact schema
plus NUL as the domain, then little-endian `u64` payload byte length and exact
payload UTF-8 bytes. Envelopes order `schema,digest,bytes,payload`.

Subject payload order is
`schema,package,version,report_digest,report_bytes,report,dependencies,capabilities`.
The raw `report` is never parsed/re-rendered for embedding. Its existing
Report-v2 binding domain stays unchanged. Dependency rows order `package,range`;
package identities are unique and self-dependencies reject regardless of range.

Lock payload order is `schema,packages,edges,target_matrix,limits,budget,nonclaims`.
Package rows order
`package,version,subject_digest,subject_bytes,report_digest,report_bytes,revision,targets,dependencies,capabilities,capability_closure`.
Their dependency rows order `package,range,selected_version`. Edge rows order
`requirement,selected,dependent`, where requirements are `package,range` and
coordinates are `package,version`. Edges point from selected dependency to
dependent and sort by selected coordinate, dependent coordinate, then range.
There is one version per identity, so dependency-first tie order is package-byte
order. Target aggregation gives `unproven` precedence over `unavailable` over
`available`. Cycles and target-inventory disagreement reject.

JSON depth is at most 128; logical work is at most 8 Mi units and cumulative
rendered strings are bounded at 64 MiB. These are content and logical-work
bounds, not a process heap, CPU, or complete denial-of-service proof.

## Subject-v5 locked producers

The [local author workflow](PACKAGE-PUBLISH-V1.md#publish-a-locked-library)
emits `semaprax.offline-semantic-package-subject.v5`. It uses that schema in
both positions and the digest framing above. The compact JSON payload uses
lexicographically sorted object keys. It binds the coordinate, canonical
manifest, two canonical `sources` in manifest order, exact leaf subject texts
in `objects`, and `inputs` containing each package, version and SHA-256 of
the complete leaf envelope. It also binds `dependencies` with authored ranges,
`minimum_compiler`, empty `capabilities`, `targets`, `schema` and `report_digest`.
The two sources and objects together must fit 4 MiB. The encoded envelope
must independently fit 4 MiB. All ordinary work and report limits apply.

Replay authenticates one to three dependency-free Subject-v3 or v4 inputs.
Each must satisfy its range and all requested targets. The checker links the
pure entry and these imports, restores its declared exports and regenerates
Report v2 over the standalone linked source. Its revision identifies this
projection. The consumer links the original importing entry, preserving one
copy of a shared dependency. Replay must reproduce the whole envelope exactly.
No test execution or publication authority follows from replay.

Resolution intersects the author's range with the tested version. Lock
generation also requires the tested subject digest, even for an alternative
with the same version. The lock retains the authored ranges. A newer compatible
dependency needs a new producer review and release. This is local evidence
independent of the historical hosted baseline.

## Subject-v4 minimum compiler

`semaprax.offline-semantic-package-subject.v4` uses its own schema plus
NUL as the digest domain. Both schema fields must name v4. Its payload
inserts exactly one string `minimum_compiler` immediately after `version`.
It follows the [project SemVer rules](PACKAGE-MANIFEST-V1.md#minimum-compiler-version).
The remaining fields, embedded Report-v2 bytes, length limits and canonical
checks are unchanged. Authoring a subject may specify a future compiler.
Subject-v3 retains its original bytes and has no declared minimum.

Call `package_lock_v3::create_subject_with_minimum_compiler` to bind a
declaration to a package, version, report, capability list and dependency
ranges. `verify_dependency_subject_with_minimum_compiler` checks integrity
and returns the declaration alongside the source facts. The declaration
is the author's claim. It cannot establish the contents of a separate
producer manifest, a publisher's identity, or compatibility with all
compiler versions. Replacing the declaration creates a different subject
digest and invalidates prior evidence.

Catalog loading authenticates all inputs. Selection still chooses the
first complete graph in Resolver-v2 order. Lock generation and replay
require the running compiler to meet every selected declaration, including
transitive requirements. An incompatible selection fails with `SPX-J147`,
the package coordinate, required version and running version. There is no
implicit downgrade to a different graph. An unused version with a valid
future requirement cannot block selection. A malformed entry always fails
authentication or validation. Lock-v3 retains its layout and commits to
each selected subject by its exact digest and length.

## Authored evidence

`src/package_lock_v3/tests.rs` adapts the exact-coordinate hostile fixtures as
exact-range cases. `tests/offline_package/ranges.rs` adds source-replayed
numeric selection, intersection/backtracking, requirement/selection binding,
raw report embedding, catalog permutation, grammar, mismatch, mutation, and
cross-input replay cases. `src/package_range.rs` owns exact/tilde/caret boundary
fixtures. These tests are covered by the v0.4.0 hosted-green regression baseline; the
full quality gate and v1/v2 preservation evidence remain required.

The subject and lock are integrity evidence, not authority. This contract adds
no registry, discovery, acquisition, network, cache, build, script, execution,
publication, signature, publisher, provenance, licence, or SBOM claim. It does
not alter any v1/v2 schema, byte stream, API, diagnostic, or CLI route.
