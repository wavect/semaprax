# Package Manifest v1

Status: implemented bounded profile; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md). Historical local,
authoring-time, ignored, device/simulator, or separately provisioned evidence
below retains its narrower scope; public promotion, registry publication and
broader product completion remain separately gated.

Audience: people and agents writing `semaprax.toml`, package-tooling authors,
and compiler contributors.

Package Manifest v1 is the extensible `semaprax.toml` layout. Older Project
Manifest schemas fix a whole-file assignment sequence; this schema uses one
closed optional-table catalog, `semaprax.manifest.v1`, then lowers each admitted
manifest to its selected frozen profile. Future tranches add a table or key to
specification; they do not add a whole-project schema.

The frozen layouts remain admitted and byte-for-byte unchanged. A project may
use either layout; the two differ only in manifest bytes.

## Manifest

The scalar contract, equivalent to the committed
[calculator project](../examples/calculator-project/semaprax.toml):

```toml
schema = "semaprax.manifest.v1"

[package]
name = "calculator"
version = "0.1.0"

[modules]
entry = "calculator.app"
sources = ["src/app.spx", "src/core.spx", "src/tests.spx"]
tests = ["calculator.tests"]

[exports]
web = ["calculator.add", "calculator.divide", "calculator.is-negative", "calculator.multiply", "calculator.not", "calculator.subtract"]
```

A command profile, equivalent to the committed
[spxgrep project](../examples/spxgrep-project/semaprax.toml), with the two
optional tables this toolchain admits beyond the profile facts:

```toml
schema = "semaprax.manifest.v1"

[package]
name = "spxgrep"
version = "0.1.0"
profile = "useful-data-command.v1"

[modules]
entry = "spxgrep.app"
sources = ["src/app.spx", "src/tests.spx"]
tests = ["spxgrep.tests"]

[exports]
web = ["spxgrep.contains"]

[command]
function = "spxgrep.contains"

[capabilities]
required = ["process.stdout.write"]

[dependencies]
bytes-util = "^1.2.0"

[targets]
matrix = ["native64", "wasm32"]
```

### Table catalog

Tables appear in this order. A table marked required must be present; an
optional table is omitted when it would be empty.

| Table | Keys | Presence | Meaning |
| --- | --- | --- | --- |
| `[package]` | `name`, `version`, `minimum-compiler`, `profile` | required | Package identity. `name` matches `[a-z][a-z0-9-]*` within 64 bytes. `version` is canonical Semantic Versioning text within 128 bytes and is always present. [`minimum-compiler`](#minimum-compiler-version) is optional. `profile` selects one profile contract from the table below; omitting it selects the scalar contract. |
| `[modules]` | `entry`, `sources`, `tests` | required | Source modules. `entry` and the single `tests` module are bounded module names and must differ. `sources` lists 2 to 16 strictly byte-sorted canonical relative `.spx` paths. |
| `[exports]` | `web` | required | Exported semantic interfaces: 1 to 32 strictly byte-sorted stable IDs, or an empty list for an `owned-data-api.v1` internal library. For a command profile it contains exactly the command function. |
| `[command]` | `function`, `input` | required for command profiles, forbidden otherwise | Entry point of a command profile. `input` is required exactly when the profile fixes an input contract. |
| `[capabilities]` | `required` | required for command profiles, forbidden otherwise | Required capabilities. Each command profile fixes the exact list. |
| `[dependencies]` | one `name = "range"` row per dependency | optional | Dependency requirements. Names are dotted lowercase package identities (`[a-z][a-z0-9._-]*` of at most 128 bytes with non-empty `.`-separated segments, e.g. `examples.meaning`), strictly byte-sorted, matching the resolver package identity; ranges use only `=x.y.z`, `~x.y.z`, or `^x.y.z` with canonical `u32` components, the grammar of [Offline Semantic Lock v3](OFFLINE-SEMANTIC-PACKAGE-LOCK-V3.md). At most 64 rows. `semaprax resolve` selects them against a content-addressed cache ([Project Dependency Resolution v1](PROJECT-DEPENDENCY-RESOLUTION-V1.md)). |
| `[dependency-policy]` | `minimum-age-days`, `allow-young` | optional, needs `[dependencies]` | The [dependency cooldown](DEPENDENCY-COOLDOWN-V1.md) that `semaprax resolve` applies and Project commands require. `minimum-age-days` is a bare whole number from 1 to 3650, the only value without quotes. `allow-young` is an optional list of `"<package>@<x.y.z>: <reason>"`, byte-sorted by package and version; each reason has 1 to 200 bytes. |
| `[dependency-sources]` | one `name = "relative.subject.json"` row per supplied package | optional | Exact scalar SEMAPRAX package closure. At most four strictly byte-sorted rows name canonical project-relative Subject-v3 or v4 files; roots and every selected transitive package are required. See [Project Dependencies v1](PROJECT-DEPENDENCIES-V1.md). |
| `[test-dependencies]` | one `name = "range"` row per dependency | optional, scalar profile | Packages that only the test module may import. Same names, ranges and bounds as `[dependencies]`, whose rows it may not repeat. See [test dependencies](PROJECT-DEPENDENCIES-V1.md#test-dependencies). |
| `[test-dependency-sources]` | one `name = "relative.subject.json"` row per supplied package | optional, needs `[test-dependencies]` | Exact subjects that the test closure adds to `[dependency-sources]`. At most four rows. Not admitted together with `[dependency-policy]`. |
| `[rust-dependencies]` | one `name = ["=x.y.z", "feature", ...]` row per crate | optional | Exact Cargo inputs for the generated scalar Native Rust SDK. At most 32 rows; names, features, and rows are canonical and collision-checked. See [Project Dependencies v1](PROJECT-DEPENDENCIES-V1.md). |
| `[interfaces]` | one `interface.id = "implementation.id"` row per binding | optional | At most 32 rows, byte-sorted by interface id. The Project is refused (`SPX-J146`) unless each implementation's contract is at least as strong as its interface's. |
| `[targets]` | `matrix` | optional | Target matrix: a non-empty, strictly byte-sorted subset of `native64` and `wasm32`. Absent means every target is admitted. |

Apart from `minimum-age-days`, values are plain strings without escapes or
one-line arrays of such strings separated by `", "`. Tables are separated by exactly one blank line, keys keep
the order of the table above, and the file ends with one LF. There are no
comments, dotted keys, inline tables, or multi-line arrays. Byte limits are
those of Project Manifest v1: 64 KiB per manifest and 16 MiB of source.

`semaprax fmt --manifest <semaprax.toml>` canonicalizes table/key/spacing
layout for a semantically valid table manifest. It uses the same schema and
profile validation as project commands and cannot repair missing or invalid
fields, source counts or ordering, test-module declarations, or unknown tables
and keys. Add `--check` to report layout drift without writing or
`--check --json` for a [byte-bound edit preview](CANONICAL-COMMENTS-V1.md#read-only-edit-preview).
Ordinary
`semaprax fmt <file>|<dir>|semaprax.toml [--check]` formats only the selected
source files and never rewrites the manifest. Frozen assignment layouts remain
strictly canonical.

### Minimum compiler version

Place `minimum-compiler` after the package version and before any profile.

```toml
schema = "semaprax.manifest.v1"

[package]
name = "calculator"
version = "0.1.0"
minimum-compiler = "0.15.0"

[modules]
entry = "calculator.app"
sources = ["src/app.spx", "src/core.spx", "src/tests.spx"]
tests = ["calculator.tests"]

[exports]
web = ["calculator.add", "calculator.divide", "calculator.is-negative", "calculator.multiply", "calculator.not", "calculator.subtract"]
```

Table layouts v1 and v2 accept one canonical SemVer 2.0.0 version within
128 bytes. A release meets the requirement of its prerelease. Numeric
prerelease identifiers compare numerically, so `rc.11` follows `rc.2`.
Build metadata survives canonical formatting and has no effect on ordering.
Omitting the key leaves the manifest bytes unchanged. Frozen whole-file
layouts have no such key.

The compiler checks its own package version when it parses the manifest,
before reading dependency contents, running the project or writing a
resolution or build output. `SPX-J147` reports both versions. Invalid
version text gives `SPX-J100`. The requirement applies to the project
whose manifest is being read. A [Subject-v4 declaration](OFFLINE-SEMANTIC-PACKAGE-LOCK-V3.md#subject-v4-minimum-compiler)
sets the minimum for a direct or transitive dependency. A Subject-v3
dependency carries no declared minimum.

### Reserved tables and keys

The following names are reserved for additive revisions of this
specification and reject today with `SPX-J120`, so an older toolchain fails
closed on a manifest that uses a newer table rather than silently ignoring it:

- tables `[agents]`, `[artifacts]`, `[compatibility]`, `[features]`,
  and `[profiles]`;
- keys `compatibility`, `license`, and `description` inside `[package]`.

Any other unknown table or key also rejects with `SPX-J120`, naming the
admitted catalog.

## Lowering

`[package] profile` selects the frozen profile contract. The parsed manifest
reports that contract through `ProjectManifest::schema`, exactly as a frozen
manifest does, and reports the source layout through
`ProjectManifest::manifest_schema` and `ProjectManifest::layout`. Every
project route, descriptor, revision store header, and generated package reads
only the contract, so a table manifest produces the same `project_schema`
values, the same web/npm/native artifacts, and the same Wasm bytes as its
frozen equivalent. The additive v26 source-command profile has only this
table layout and its explicitly admitted native target. Only the manifest bytes differ, and with them the
canonical manifest embedded in images, revision-store entries, and candidate
archives.

| `profile` | Contract | Owning specification |
| --- | --- | --- |
| omitted | `semaprax.project.v1` | [Project Manifest v1](PROJECT-MANIFEST-V1.md); `check`, `run`, `test`, native and web builds of modules beyond it: [Project Program v1](PROJECT-PROGRAM-V1.md) |
| `useful-text-consumer.v1` | `semaprax.project.v2` | [Project Manifest v2](PROJECT-MANIFEST-V2.md) |
| `useful-data.v1` | `semaprax.project.v3` | [Project Manifest v3](PROJECT-MANIFEST-V3.md) |
| `useful-data-command.v1` | `semaprax.project.v4` | [Project Manifest v4](PROJECT-MANIFEST-V4.md) |
| `useful-data-command.v2` | `semaprax.project.v5` | [Project Manifest v5](PROJECT-MANIFEST-V5.md) |
| `language-command-io.v1` | `semaprax.project.v6` | [Bounded Language Command IO v1](BOUNDED-LANGUAGE-COMMAND-IO-V1.md) |
| `line-command-io.v1` | `semaprax.project.v7` | [Project Manifest v1, v7 profile](PROJECT-MANIFEST-V1.md#additive-project-manifest-v7-line-command-profile) |
| `source-command.v1` | `semaprax.project.v26` (table only) | [Linked Native Source Commands](PROJECT-MANIFEST-V26.md) |
| `language-command-io.stream-data.v1` | `semaprax.project.v27` (table only) | [Stream Data Command v1](STREAM-DATA-COMMAND-V1.md) |
| `source-command.resource-output.v1` | `semaprax.project.v28` (table only) | [Source-command resource output](PROJECT-MANIFEST-V28.md) |
| `owned-data-api.v1` | `semaprax.project.v8` | [Public Owned Data API v1](PUBLIC-OWNED-DATA-API-V1.md) |
| `flat-owned-record-api.v1` | `semaprax.project.v9` | [Public Flat Owned Record API v1](PUBLIC-FLAT-OWNED-RECORD-API-V1.md) |
| `owned-utf8-api.v1` | `semaprax.project.v10` | [Public Owned UTF-8 API v1](PUBLIC-OWNED-UTF8-API-V1.md) |
| `nested-owned-record-api.v1` | `semaprax.project.v11` | [Public Nested Owned Record API v1](PUBLIC-NESTED-OWNED-RECORD-API-V1.md) |
| `network-command-io.v1` | `semaprax.project.v12` | [Bounded Language Network I/O v1](BOUNDED-LANGUAGE-NETWORK-IO-V1.md) |
| `https-command-io.v1` | `semaprax.project.v13` | [HTTPS Client I/O v1](HTTPS-CLIENT-IO-V1.md) |

The `[exports]` table remains required. The additive
[IO Cursors v1](IO-CURSORS-V1.md) library route permits `web = []` for the
`owned-data-api.v1` profile in either layout. That route checks internal
entry/test closures and produces no public descriptor or public package;
nonempty selections retain all existing public API rules. Other profiles
still require nonempty exports.

The profile-specific rules the frozen layouts encode by position apply
unchanged: the six command profiles require `[command]` and the exact
`[capabilities] required` list of their contract, `useful-data-command.v2`
requires `input = "stdin-bytes+one-utf8-arg.v1"`, the four `-io.v1` profiles
require `input = "argv-utf8+stdin-bytes.v1"`, and every other profile forbids
both tables. The scalar contract additionally carries a `version`, which the
frozen v1 layout lacks; `ProjectManifest::package_version` reports it.

## Interfaces

An interface is an ordinary function, usually of a package, whose `requires`
and `ensures` state what is needed; a row of `[interfaces]` binds another
function to it. Loading the Project checks that the two have the same parameter
and result types, that each `requires` of the implementation follows from the
interface's, and that each `ensures` of the interface follows from the
implementation's `ensures` under the interface's `requires`. The prover is that
of contract certificates (`linear-paths.v1`, see
[Contracts and Tests Facts v1](CONTRACTS-AND-TESTS-FACTS-V1.md)); a clause it
cannot read or show is refused. Neither body is read, and no call is
redirected: callers name the function they call.

## Canonical bytes

A manifest is admitted only when its bytes equal its own canonical rendering,
the same rule the frozen layouts follow, so the bytes bound into project
revisions, images, and stores are unique for a given meaning. A non-canonical
table manifest rejects with `SPX-J100` and a `help` line naming the first
differing line, for example
`line 8: expected `entry = "calculator.app"`, found `sources = [...]``. A
comment or a doubled space is therefore a diagnostic, not a silent
normalization.

## Semantics of the optional tables

`[dependencies]` has two explicit sources. Compiler-bundled `std.*` packages at
version `0.1.0` are range-checked and linked from the immutable built-in
inventory. Ordinary packages require `[dependency-sources]`, whose exact held
Subject-v3 or v4 closure is replayed and resolved for every declared target before
its embedded sources enter the workspace. `[rust-dependencies]` is separate:
it contributes exact dependencies and deterministic re-exports only to a
scalar Project's generated Native Rust SDK. Neither route performs implicit
network access. [Project Dependencies v1](PROJECT-DEPENDENCIES-V1.md) owns the
complete semantics and authority boundary.

`[targets] matrix` gates Project builds. `web`, `wasm`, `npm` and `oci`
require `wasm32`. The [OCI artifact](OCI-DEPLOYABLE-ARTIFACT-V1.md)
carries a Wasm module and lacks a runnable operating system image.
`native` and the private toolchain's `rust` target require `native64`. A target the
matrix excludes rejects with `SPX-J122` after project admission and before any
output effect. The matrix is a declaration of intended targets, not proof
that a target builds, runs, or is supported on any host.

### Read-only target query

```sh
semaprax check examples/calculator-project --targets
semaprax check examples/source-command-project --targets --target oci
```

Pass a Project directory or `semaprax.toml`, followed by `--targets` and
optionally `--target <name>`. The query always emits JSON. It uses the
same authenticated Project check, including the final recheck, as
`check <project> --json`. It creates no build output and does not probe
a C toolchain, hardware or deployment environment.

A successful lookup writes one `semaprax.project-targets.v1` object and
LF. `scope` is `manifest_only`. `revision` is the checked Project revision.
`matrix` is the declared family list or null when the table is absent.
`default` is the build parser's default name, even if the matrix excludes
it. `targets` maps each visible name to `[required_family, refusal_code]`.
A null code means this matrix permits the family. `SPX-J122` means the
matrix excludes it. The standalone catalog contains `native`, `web`,
`wasm`, `npm` and `oci`. Only a private toolchain host also exposes `rust`.

An inventory returns exit 0 even when it contains refusals. A focused
query returns only that row and exits 1 for an excluded family or 0
for an allowed one. Invalid selection, unavailable names and extra flags
return 2 on stderr. A failed Project check returns 1 with ordinary
structured diagnostics and no matrix response. Require the exact schema
and scope before interpreting the status. Never combine observations
across revisions or toolchain classes.

Profile-specific backend checks, platform restrictions, tool availability
and publication rules remain in force during an actual build.
Add `--explain` to a focused `native`, `web` or `wasm` query to run its emitter
in memory. The [backend explanation](BACKEND-BLOCKERS-V1.md) reports
scalar call paths or the first refusal from a named profile. Pass
`--revision REVISION` to reject a stale selection. The matrix
does not specify a CPU instruction level. The [separate ELF metadata
reader](ELF-ISA-V1.md) inspects a supplied x86-64 artifact after a build.

## Diagnostics

For table headers, malformed assignments and dependency ranges, `check`
points to the line in the selected `semaprax.toml`. With `--json`, start
and end are UTF-8 byte offsets, and line and column start at one.
A duplicate table or key points to the second declaration and includes
the first as a related location. A malformed assignment does not echo
its value. Canonical layout hints for parsed manifests retain their
first-difference preview. An unavailable manifest reports `SPX-J102`
before parsing. See the [focused checks](../scripts/test-manifest-locations.py).

| Code | Meaning |
| --- | --- |
| `SPX-J100` | Manifest grammar: missing or mistyped required key, foreign profile facts, dependency or target grammar, or non-canonical bytes (with a first-differing-line `help`). |
| `SPX-J101` | Capacity: manifest bytes, source count, export count, or dependency count over the frozen bounds. |
| `SPX-J120` | A reserved or unknown table or key. The message names the reserved name or the admitted catalog. |
| `SPX-J121` | A dependency is not in the bundled standard-library inventory or its range excludes the bundled version. |
| `SPX-J122` | A CLI build target outside the declared `[targets] matrix`. |
| `SPX-J123` | An ordinary local SEMAPRAX dependency subject or its complete per-target closure fails replay or resolution. |
| `SPX-J147` | The project requires a newer SEMAPRAX compiler. |

## Evidence and nonclaims

`tests/project.rs::minimum_compiler` covers both layouts, admission,
refusals and unchanged files after a failed command.

`tests/project.rs::package_manifest_v1` pins: the lowering of all thirteen
profiles against their frozen equivalents, including `is_vN` and the
per-profile command rules; the reserved and unknown table and key rejections;
the first-differing-line canonical diagnostics; the dependency grammar and the
`SPX-J121` CLI rejection; exact SEMAPRAX and Rust dependency tables, ordinary
package linking, and tamper rejection; the target grammar, `SPX-J122` CLI
rejection, and an admitted web build; `check`, `test`, `run`, `project-image`,
project `lock`, and web `build`
over the calculator example rewritten into the table layout, with byte-equal
Wasm against the frozen manifest; `check` and `test` over the spxgrep command
example; and canonical parsing of every `toml` block in this document.

This specification does not claim package acquisition, a registry, trusted
publisher provenance, Cargo vendoring, feature flags, agent definitions,
build profiles, generated-artifact records, a compatibility policy, licenses,
provenance, or an interface digest. Those are the reserved names above and
the subjects of [Offline Semantic Lock v3](OFFLINE-SEMANTIC-PACKAGE-LOCK-V3.md),
[Offline Resolver v2](OFFLINE-PACKAGE-RESOLVER-V2.md), and
[Compatibility Evidence v1](OFFLINE-PACKAGE-COMPATIBILITY-EVIDENCE-V1.md),
which still operate on caller-supplied envelopes rather than ambient inputs.
`semaprax project-scaffold` continues to print the frozen v1 layout.
