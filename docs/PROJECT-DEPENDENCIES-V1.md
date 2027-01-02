# Project Dependencies v1

Status: implemented bounded dependency profile; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md).
The public-support decision remains separate.

Audience: application authors, package authors, Rust host-adapter authors, and
compiler contributors.

Scalar `semaprax.manifest.v1` projects have two separate dependency routes.
SEMAPRAX packages are replayed, resolved and linked into the checked semantic
workspace. Rust crates are exact inputs to the generated Native Rust SDK
package, available only to Rust host code. Neither route gives the compiler
ambient network access. The package route also supports
[owned-data stream commands](#owned-data-stream-commands).

## SEMAPRAX package closure

`[dependencies]` remains the version-range root set. A build consumes ordinary
packages only when `[dependency-sources]` names project-relative Subject-v3, v4 or v5
JSON files:

```text
[dependencies]
acme.math = "^1.2.0"

[dependency-sources]
acme.math = "vendor/acme-math.subject.json"
```

The table has at most four rows, is strictly byte-sorted by package identity,
and uses canonical relative `.json` paths. It lists the entire finite dependency closure, including transitive packages,
not just the roots. Each held file
must independently replay as a Semantic Package Subject and its
Semantic Package Report v2. [Locked producers](OFFLINE-SEMANTIC-PACKAGE-LOCK-V3.md#subject-v5-locked-producers)
reconstruct the report and require the exact tested inputs, including
[shared dependencies of other producers](OFFLINE-SEMANTIC-PACKAGE-LOCK-V3.md#subject-v6-nested-producers). The table key must equal the subject coordinate's
package name.

For every declared target, or both `native64` and `wasm32` when `[targets]` is
absent, the compiler runs Offline Resolver v2 over exactly those subjects. All
root ranges, transitive ranges, target availability, and declared capability
limits must pass. The selected coordinates must equal the complete supplied
set, so unused alternatives and incomplete closures fail closed. Ordinary
subjects cannot replace compiler-bundled `std.*` packages.

A manifest with `[dependency-policy]` also needs a pinned resolution of exactly
these subjects for each target; see
[Dependency Cooldown v1](DEPENDENCY-COOLDOWN-V1.md#project-commands).

Only the authenticated canonical source embedded in each selected subject is
lent to the ordinary workspace linker. A package report's required `main`
function is a report anchor and is omitted from the linked application; all
other stable declarations remain available through normal `use` resolution.
The synthetic source path includes the exact subject digest, so Project and
workspace revisions change when any selected envelope changes.
The admitted package consumers in v1 are the scalar Project profile and
`language-command-io.owned-data.v1`.

A package's backend report describes the provider in isolation. Check the
linked project against its own export profile and verify the installed
subjects with `semaprax lock PROJECT --verify` before building. Scalar
consumers can call pure helpers that [build text locally](WASM-SCALAR-EXPORTS-V1.md#local-text-builders)
and return a scalar. The installed subject and the same project-local body
go through the same admission checks.

The additive ScalarV1 internal-body profile is not selected from dependency
provenance. Any exact reachable body may contain the admitted flat concrete
generic owned-byte record composition under
[Concrete Generic Owned-Byte Records v1](CONCRETE-GENERIC-OWNED-BYTE-RECORDS-V1.md),
provided every callable and selected Project export retains the frozen
value-scalar signature. The generic record, its template and its owner never
cross a call or export boundary. This specification supplies executable
cross-package evidence through one independently replayed dependency whose
export is exactly `fn() -> i64`; it does not make dependency origin part of the
ScalarV1 body classifier. Project-source admission remains unchanged.
Subject-v3, Report-v2, resolver, manifest, public descriptor and scalar Wasm
schema spellings are unchanged, as are projections for previously admitted programs.

The manifest, project sources, dependency subjects, and ancestor directories
remain held through the operation and are rechecked after publication. Subject
bytes share the resolver's bounded catalog budget; embedded source bytes share
the Project's 16 MiB source budget, and declared plus dependency sources share
the 16-file workspace limit. Check, test, run, image, lock, Web, npm, and native
routes therefore consume one authenticated dependency closure without a cache,
registry, subprocess, acquisition step, or source rewrite.

To keep a consumer on a checked provider while another agent edits it, use the
opt-in [package checkpoint tool](../scripts/package_checkpoints/README.md). It
writes these subject files from an explicit checkpoint and never from a live
provider during refresh.

## Owned-data stream commands

The [release verifier regression](../examples/release-inspector/stream/README.md#reuse)
exercised the same local subject in a scalar consumer and a native stream
command on macOS arm64. The run covered explicit lock verification, changed
and truncated subjects, and denied clock access in both subject versions.

A manifest with `profile = "language-command-io.owned-data.v1"` may use
`[dependency-sources]`. The subject format, replay, offline resolution, exact
closure, byte limits, held-file rechecks, lock and revision binding are those
of the scalar profile. No other command profile admits the table.

Run `semaprax lock . --verify` explicitly before building a pinned project.
Ordinary `check` and `build` do not read the lock. A valid replacement at the
same coordinate changes the lock even when its signatures are unchanged.

- The stream command rejects both `[rust-dependencies]` and
  `[test-dependencies]`.
- The project grants stay the four fixed `process.*` capabilities. A package
  may declare only a subset of them, and its subject must list every permit of
  its source. Any other capability fails with `SPX-J123`.
- `package subject` still takes one source file without imports. It derives
  the sorted capabilities from the module permits in the checked report
  with or without `--minimum-compiler`. A pure module has an empty list.
  Consumers independently check the source against the list and the list
  against the project grants.
- Each package function that a root reaches must have a signature that the
  stream profile admits. A subject can list a wider signature under
  `unproven_exports`. The profile still checks each reachable signature.
- The stream linker refuses a package module with interfaces, generic
  functions or generic types, so the generic import below is scalar only.
- Without `[targets]` the closure must resolve for `native64` and `wasm32`.

## Test dependencies

Status: implemented for the scalar profile; no hosted evidence yet.

`[test-dependencies]` pins packages for the test module only.
`[test-dependency-sources]` lists the subject files that the test closure
adds, transitive packages included:

```text
[dependencies]
acme.math = "^1.2.0"

[dependency-sources]
acme.math = "vendor/acme-math.subject.json"

[test-dependencies]
acme.testkit = "^1.0.0"

[test-dependency-sources]
acme.assert = "vendor/acme-assert.subject.json"
acme.testkit = "vendor/acme-testkit.subject.json"
```

The production closure is replayed and resolved first, alone. The test closure
is then resolved over both sets of files with the same targets and the same
capability limits. Each authenticated package source's permits must also be
listed in its subject, so subject metadata cannot conceal an effect. Tests
therefore run against the production versions. A test package that needs
another version of a production package, asks for a
capability the project does not grant, or misses a transitive file fails with
`SPX-J123` and the prefix `test dependency closure:`. A bundled `std.*`
package can also be a test dependency and needs no source row.

Only the module in `[modules] tests` may import a test package. An import from
any other module, a production package included, fails with `SPX-J148`. So does
a production import of the test module. If a persistent function names an
imported test type in its signature, a second `SPX-J148` names that function.

A project with this table is built twice. The complete revision identifies the
project and its test evidence. The production revision is built without the
test packages and with a fixed text in place of the test module. The native
executable, Web bundle, OCI layout, C and OpenAPI carriers, WIT interface and
Native Rust SDK all come from the production revision and carry its identity.
An edit to the test module or to a test package changes the complete revision
and none of those bytes. `ProjectTargetCache` uses the production revision in
its keys. `ProjectRevision::production_cache_key` and `test_cache_key` give a
host one domain-separated key for each side. Project Lock v1 records both in
`test_dependencies`.

Limits:

- A project without `[test-dependencies]` keeps its single revision, so an
  edit to its test module still changes the identity inside its artifacts.
- The path of the test module and its module name are production inputs.
- The wider [joined program](PROJECT-PROGRAM-V1.md) route does not accept the
  table. A project that needs that route gets the scalar linker's refusal.
- `[dependency-policy]` pins do not cover test packages, so the manifest
  refuses the combination with `[test-dependency-sources]`.
- `resolve`, `add`, `package update`, `package impact` and `package inspect`
  read only the production tables. Write and review the test tables by hand.
- The compiler keeps no store of test results. `test_cache_key` is for a host
  that has one.
- A native law about a function of the test module fails the production build.
- Both closures share the limits of 16 sources and of total subject bytes, and
  the second build adds to the time of every load.

## Verify calls to a locked provider

Use [contract verification on a locked entry](../scripts/graph_review/VERIFY-CONTRACTS.md#verify-a-locked-dependency)
to check a pure scalar caller and its linked helper bodies. The receipt
lists each covered function by module and persistent ID. For generic
helpers it also lists every checked substitution. The proof covers those
concrete calls only. To verify the example below, give the identity helper
`ensures result == value`, declare `ensures result == 42` on both
`answer` and a `main` returning its value, then regenerate the subject and
lock. The imported instances appear separately as `i64` and `bool` in
`project.instances` on the proof receipt.

## Import a generic function

Give a reusable function a persistent identity. Save this provider as
`identity.spx` outside the consumer's listed modules.

```text
module acme.generic;

@id("acme.generic.identity")
fn identity<T>(value: T) -> T
{
    value
}

@id("acme.generic.main")
fn main() -> i64
{
    0
}
```

From the consumer directory, create a fresh dependency file. The shell
opens the redirection target before the compiler runs. Avoid overwriting
an existing working file.

```sh
mkdir -p vendor
semaprax package subject identity.spx --version 1.0.0 > vendor/acme-generic.subject.json
```

To declare a minimum compiler for consumers, append
`--minimum-compiler 0.15.0` after the version argument and before
redirection. This emits [Subject-v4](OFFLINE-SEMANTIC-PACKAGE-LOCK-V3.md#subject-v4-minimum-compiler).
The source-file command reads no producer manifest. Specify the requirement
explicitly even when your own project declares one. Without the option,
the command emits the same Subject-v3 bytes as before.

In `semaprax.toml`, select that exact file and a compatible range.

```toml
[dependencies]
acme.generic = "^1.0.0"

[dependency-sources]
acme.generic = "vendor/acme-generic.subject.json"
```

The consumer imports by provider module and function ID. A local alias
does not change the provider's identity. This module calls the same
function at two concrete types.

```text
module consumer.api;
use function @id("acme.generic.identity") from acme.generic as identity;

@id("consumer.answer")
fn answer() -> i64
{
    let number = identity<i64>(41);
    let enabled = identity<bool>(true);
    if enabled { number + 1 } else { 0 }
}
```

Call `consumer.answer` from the application entry point. The
[complete runnable fixture](../scripts/test-package-subject.py)
includes the manifest, entry, tests and a scalar Web export.
Format the consumer, create its lock once and verify it before use.

```sh
semaprax fmt .
semaprax lock . --write
semaprax lock . --verify
semaprax package inspect . --provider acme.generic
semaprax package instances . acme.generic.identity
semaprax run .
```

The imported body must be self-contained and effect-free for this route.
Parameters are passed by value. Signatures use Copy scalars and direct
type parameters. A call to a provider-local helper or a caller declaration
that captures a builtin name prevents a portable import. Each concrete
call still goes through ordinary type, ownership and target checks.

Report v2 classifies the template as `generic_function` under
`unproven_exports`. The checked source in Subject v3 supplies the template
to the Project linker. Project graph v8 tracks its imported identity.
The [instance list](SEMANTIC-IMAGE-FUNCTION-INSTANCES-V1.md) binds
the resulting substitutions to the provider path and Project revision.
Only the monomorphic `consumer.answer` crosses the scalar Web ABI.
This route does not establish a generic foreign calling convention.

For imports with internal owned vectors and scalar callbacks, see
[lock and inspect a joined program](PROJECT-PROGRAM-V1.md#lock-and-inspect-a-joined-program).
The same commands select the program evidence schemas after the scalar
linker declines the wider signature.

## Rust crate inputs

`[rust-dependencies]` has at most 32 strictly byte-sorted Cargo package names.
Each value is a one-line array whose first item is an exact `=x.y.z` version;
remaining items are strictly byte-sorted Cargo feature names:

```text
[rust-dependencies]
same-file = ["=1.0.6"]
serde = ["=1.0.228", "derive", "std"]
```

The table is bound into the authenticated canonical Project manifest. On
`semaprax-full build ... --target rust`, the generated SDK `Cargo.toml` maps
each package to a private deterministic dependency alias and preserves the
exact version and feature set. `src/lib.rs` re-exports it as
`rust_dependency_<package_name_with_hyphens_as_underscores>`. The private
aliases avoid depending on a package's library-target name; colliding public
aliases are rejected by manifest admission.

Rust crates do not become SEMAPRAX modules and cannot add effects or authority
to checked SEMAPRAX code. They are conveniences for the Rust implementation of
`NativeRustSdkImports` and for Rust consumers of the generated package. Cargo,
run later and explicitly by the consumer, owns registry configuration,
acquisition, transitive resolution, checksums, and `Cargo.lock`. An offline
consumer can generate and commit a lock from a pre-populated Cargo cache and
then build with `--locked --offline`.

### Calling any declared crate from SEMAPRAX

There is no crate allowlist. Any Cargo package admitted by the canonical
`[rust-dependencies]` grammar can implement a typed `import rust fn` boundary.
The SEMAPRAX side declares only the stable ID, scalar signature, effects, and
failure policy it can verify:

```text
permit { host.filesystem }

@id("app.host")
interface Host permits { host.filesystem } {
    @id("app.host.same-file")
    import rust fn same_file(value: i64) -> i64
        effects { host.filesystem }
        failure status "app.host.v1";
}

@id("app.checked")
fn checked(value: i64) -> i64 uses { host.filesystem } { same_file(value) }
```

The generated SDK turns that import into a method on `NativeRustSdkImports`.
Host code implements the method with the dependency re-export; for example:

```rust
use semaprax_generated_native_rust_sdk::{
    rust_dependency_same_file, NativeRustSdkImportResult, NativeRustSdkImports,
};

struct Host;

impl NativeRustSdkImports for Host {
    fn spx_app_dot_host_dot_same_hyphen_file(
        &mut self,
        value: i64,
    ) -> NativeRustSdkImportResult<i64> {
        match rust_dependency_same_file::is_same_file(".", ".") {
            Ok(true) => NativeRustSdkImportResult::Success(value + 1),
            Ok(false) => NativeRustSdkImportResult::Success(value),
            Err(_) => NativeRustSdkImportResult::HostFailure,
        }
    }
}
```

This pattern works for any crate because the adapter owns conversion between
the crate's Rust API and the closed SEMAPRAX import ABI. Crate-specific Rust
types, traits, generics, lifetimes, async runtimes, macros, and unsafe contracts
remain on the Rust side; they are never guessed or smuggled into checked
SEMAPRAX types. Declared effects remain mandatory even when the chosen crate
can perform more operations than one adapter method exposes.

## Diagnostics

| Code | Meaning |
| --- | --- |
| `SPX-J100` | A dependency table, exact Rust version, feature, name, order, or path violates the canonical manifest grammar. |
| `SPX-J101` | A dependency inventory or byte budget exceeds its bound. |
| `SPX-J121` | A dependency without an ordinary subject is not in the bundled standard-library inventory, or its range excludes the bundled version. |
| `SPX-J147` | A selected dependency or the project requires a newer compiler. |
| `SPX-J123` | The held ordinary subject inventory, replay, target resolution, selected closure, or package identity fails closed. |
| `SPX-J148` | A production module imports a test-only package or the test module, or exposes a test-only type. |

## Evidence and nonclaims

`tests/project.rs::package_manifest_v1` pins canonical parsing and rejection,
an exact Subject-v3 package linked through check, test, run, project image,
project lock, and Web build, Rust and SEMAPRAX tables together, and tamper
failure. `tests/project.rs::test_dependencies_v1` compares production artifacts
across test-only edits and pins the refusals of the test closure. It compares
the C translation unit of the executable, not linked executable bytes. The
Native Rust builder's unit and effectful integration tests pin the
generated Cargo requirements, deterministic re-exports, offline lock
generation, and `cargo check --locked --offline`. Repository full quality is
the local preservation gate.

The additive generic-owned dependency gate exercises the provenance-independent
ScalarV1 internal-body profile through the ordinary package path. Its focused
local evidence authenticates an exact dependency whose no-argument `i64` function
internally constructs, relays and settles the bounded generic record, then
executes the scalar Project through the interpreter, native C11 `-O0`/`-O2`,
Core-Wasm and the unchanged scalar Web build. Public-selection escape and
dependency-subject tamper reject before execution. This exact fixture is
selected by the independent `GEN-05B generic instance semantic closure` Linux
job. Its successful exact-commit hosted result is recorded in the
[owning evidence status](CONCRETE-GENERIC-OWNED-BYTE-RECORDS-V1.md); it does not
promote the broader dependency, publication, or public generic ABI surfaces.

This version does not acquire packages, contact a registry, establish trusted
publisher provenance, solve license policy, vendor a Cargo closure, or promote
a stable ecosystem ABI. For the scalar profile it does not admit generic or
owned cross-package signatures, dependency types in Project source, or
aggregate public exports.
It permits arbitrary declared crates behind explicit
typed adapters; it does not automatically project arbitrary raw Rust APIs or
Rust-only types into SEMAPRAX. Those require separate authority, provenance,
ABI, and hosted conformance contracts.
