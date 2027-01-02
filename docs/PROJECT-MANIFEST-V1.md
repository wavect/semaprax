# Project Manifest v1

Status: implemented bounded profile; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md). Historical local,
authoring-time, ignored, device/simulator, or separately provisioned evidence
below retains its narrower scope; public promotion, registry publication and
broader product completion remain separately gated.

Audience: language users, tool authors, and compiler contributors.

Use Project Manifest v1 to check, run, test, or build one explicitly listed
multi-file pure-scalar program. Each invocation resolves the program in memory
with Semantic Workspace Phase-A, then links the entry and test functions with
the functions they call. The result is validated HIR, the compiler's resolved
program representation. It creates no `.semaprax-workspace`, generation,
`ACTIVE` pivot, cache, lock, source rewrite, dependency resolution, or third
workspace.

The manifest describes build inputs. It does not grant managed Semantic
Workspace or Workspace Transaction authority, publish source state, or create
a reusable authorization token.

## Manifest

The manifest path must be named `semaprax.toml`. It is canonical UTF-8 without
a BOM or CRLF, is at most 65,536 bytes, and has exactly these six assignments
in this order followed by one LF:

```toml
schema = "semaprax.project.v1"
name = "calculator"
entry = "calculator.app"
sources = ["src/app.spx", "src/core.spx", "src/tests.spx"]
web_exports = ["calculator.add", "calculator.divide", "calculator.is-negative", "calculator.multiply", "calculator.not", "calculator.subtract"]
tests = ["calculator.tests"]
```

The checked example is [examples/calculator-project/semaprax.toml](../examples/calculator-project/semaprax.toml).
Unknown, repeated, reordered, omitted, or noncanonical assignments are
rejected.

| Field | Rule |
| --- | --- |
| `schema` | Exactly `semaprax.project.v1`. |
| `name` | Lowercase `[a-z][a-z0-9-]*`, 1–64 bytes. |
| `entry` | One bounded module name, at most 240 bytes. |
| `sources` | Strictly sorted, unique explicit canonical relative `.spx` paths; 2–16 entries, each at most 240 bytes. |
| `web_exports` | Strictly sorted, unique lowercase `[a-z0-9._-]` stable IDs; 1–32 entries, each at most 128 bytes. |
| `tests` | Exactly one bounded module name, at most 240 bytes. |

The total exact source input is at most 16 MiB. There are no dependencies,
package names, version ranges, registries, discovery rules, capability grants,
environment interpolation, include directives, or extension keys.

## Admission and linking

The loader holds and authenticates the manifest, every declared source, and its
directory ancestry; it rejects aliases, symlinks/reparse points, duplicate
physical source files, noncanonical source text, and final input drift. It
then supplies precisely the listed source bytes to the existing Semantic
Workspace Phase-A preflight once. That preflight retains its usual bounded
explicit stable-ID function-provider/DAG checks; it is not Semantic Workspace
initialization and does not publish an immutable generation.

Project v1 additionally admits only the complete pure-scalar authenticated set:

- a module is permit-free and its functions effect-free, unless every one of
  those permits and effects is declared by a retained Native Rust import;
- a generic function may take and return scalars and its type parameters, and
  [another module may call it](WORKSPACE-SEMANTIC-GRAPH-V1.md#generic-functions-of-another-module);
  the linker keeps each instance that a closure reaches once. An export is not
  generic. A `use type` edge names a class or a
  [Copy record or variant](WORKSPACE-SEMANTIC-GRAPH-V1.md#records-and-variants-of-another-module),
  and the only admitted interface declaration is one whose imports are
  all `import rust fn` callbacks; an ordinary interface import has no scalar
  calling convention and is rejected;
- each executable function has only by-value `i64`/`bool` parameters and an
  `i64`/`bool` result;
- the entry and sole test modules each define exactly one explicitly identified
  `main`. A provider module cannot define `main`. A scalar test module can
  import an ordinary function from the declared entry module. When linking
  the test program, the linker omits the already checked application
  `main` by its exact identity. Importing that `main` still fails.

The additive ScalarV1 internal-body profile does not change these Project-source
or public rules and is not keyed by dependency provenance. An exact reachable
body may internally contain the admitted flat concrete generic owned-byte
record composition, but every callable and selected export keeps its frozen
value-scalar signature; the template, record and owner remain internal. The
focused cross-package fixture reaches that general classifier through an exact
Subject-v3 dependency exporting only `fn() -> i64`. A source lookalike or a
generic/owned boundary signature remains rejected. Project Manifest v1, package
Report-v2, public scalar descriptor and Wasm package schema spellings remain
unchanged, as do prior-program projections.

Each entry or test closure contains that function and its transitive explicit
function providers: the functions it needs, directly or through other calls.
Explicit stable-ID `use function` provider edges are the sole cross-file
composition mechanism. Reverse consumers are excluded.

Retained functions keep their real resolved bodies, stable identities, display
names, and source identity origins. There are no imported default-body stubs or
synthetic `main` declarations. Two modules may use the same display name because
linkage and calls use stable IDs. Before invoking a backend, the linker rebuilds
the cleanup inventory and plans for each closure and validates the HIR.

A Project v1 entry closure that declares a Native Rust callback is admitted
through a separate route that derives no target at all. WebAssembly rejects
native Rust imports (`SPX-W114`) and the ordinary native backend cannot lower a
callback call site, so such a Project has no Web target and no scalar Web
module. Its admission instead proves, under `SPX-J117`, that every selected
export names an explicitly identified monomorphic function, that the selected
identities are in canonical manifest order with no duplicate, that each has at
most eight by-value `i64`/`bool` parameters and an `i64`/`bool` result, and
that every effect it declares is granted by a declared callback. A Project that
declares no callback keeps the previous route unchanged: the scalar Web module
is still emitted and admitted, byte for byte.

This callback route produces no Web artifact or scalar WIT descriptor. The
public scalar WIT accessor therefore fails closed with
`SPX-J105`. The manifest field is still spelled `web_exports`. For a callback
Project it names the exported functions selected for the generated Rust SDK
even though the Project has no Web target. The frozen v1 field name does not
imply Web support: its meaning depends on the admitted route. The only consumer is
the
generated C and safe Rust bridge that the Native Rust SDK builder renders from
the linked HIR.

## CLI and artifacts

`check` with no input checks `./semaprax.toml`; `check semaprax.toml` and
`check --manifest-path <semaprax.toml>` select an explicit manifest. Likewise,
`build` without an input selects `./semaprax.toml`, while `build
semaprax.toml` and `build --manifest-path <semaprax.toml>` select an explicit
manifest. For `check`, `run`, `test`, `build`, and `fmt`, a positional operand
that names an existing directory selects the `semaprax.toml` inside it, with
inert `.` components removed; `--manifest-path` is never resolved this way, and
a directory without a manifest reports `SPX-J102` for that path. `fmt <dir>`
and `fmt semaprax.toml` do not load the authenticated semantic project, but
they reject a symlink/reparse point in the selected directory, manifest, or
source ancestry before writing. They format every `sources` entry in manifest
order through the single-file comment-preserving projection, parse every file
before writing any, and with `--check` print one
`<path>:<line> is not canonically formatted` line per drifting file, naming
its first differing line, and exit one; a manifest that cannot be read is
reported as `cannot read
<path>`. For read-only [batch previews](CANONICAL-COMMENTS-V1.md#project-batch-preview),
the exact manifest binds the ordered source list. Each change uses a source
index and original byte ranges. Retain the complete original inventory for
reconstruction.

Project builds publish these explicit targets:

- `--target web` (the default) publishes the digest-bound scalar Web package;
- `--target npm` publishes the same package with a name and version, so that
  npm can install its folder. A manifest without a version gets `0.0.0` and
  `private`;
- `--target native` publishes one linked entry-closure executable compiled by
  the same held Clang C11 pipeline as the single-file native lane.

`check` retains its parsed source or Project selector through dispatch.
For a single source, `check --json file.spx` and `check file.spx --json`
select the same file and diagnostic mode; the option token is never reparsed
as a source path. Project selection and its default manifest remain unchanged.
On Windows, an extensionless Project-native output receives exactly one `.exe`
extension. Explicit existing extensions are retained; Unix names are unchanged.
The routing and naming regressions in `tests/cli_check_routing_v1.rs` and
`src/cli/native_output_tests.rs` are implemented.

`run` and `test` execute in process from the already authenticated linked HIR.
They do not emit C or Wasm, create a temporary executable, spawn a process,
reparse sources, relink declarations, or create project state. `run` evaluates
the exact entry-module `main` and prints its `i64` result. `test` evaluates the
manifest-declared test-module `main`, and then each zero-parameter `i64`
function of that module whose name starts with `test_` as a named case; zero
passes and any nonzero result fails. There is no filesystem test discovery.
[Project Test Cases v1](PROJECT-TEST-CASES-V1.md) owns the case rule, the
human report, the additive `cases` array, and the contract-failure detail that
accompanies a language failure. Both commands distinguish a
language failure, fuel exhaustion, and call-depth exhaustion, and `--json`
emits a deterministic `semaprax.project-execution.v1` envelope binding the
project and Workspace revisions, closure role and module, stable entry ID,
fuel accounting, outcome, nonclaims, and a domain-separated payload digest.
The public `project::verify_execution_envelope` route independently enforces
the closed schema, semantic bounds, status/outcome vocabulary, exact canonical
reconstruction, and digest before accepting report bytes; verification grants
no execution or other authority.

The entry and web exports come exclusively from the authenticated manifest, so
`--function` and `--export` are rejected for this route, as is the
`native-callable` target.

Native publication compiles exactly the linked entry HIR that Web publication
and internal native lowering-equivalence evidence consume; it performs no
parsing or re-resolution. Project v5 and v6 dispatch their manifest-selected
command stable ID through the fixed native-command process compiler; they do
not fall back to the ordinary `main`. The destination must not exist
(`SPX-I307`), so a native build never clobbers an existing file; the immediate
pre-check window is trusted and is not a hostile-window publication contract.

The linked entry HIR also feeds internal native C lowering/equivalence evidence.
The Web package has the separate `semaprax.web-project.v1` manifest binding
project revision, Workspace Phase-A revision, entry module, selected exports,
and exact artifact digests. The test closure is retained for the bounded
project runner and backend equivalence evidence; it is not a general test
framework or discovery system.

Additive [Project Agent Transport v2](PROJECT-AGENT-TRANSPORT-V2.md) retains the
same one-time Phase-A products inside a sequential `semapraxd --stdio` process:
entry/test HIR, one complete declared-project graph, and one typed context
index. It reauthenticates held inputs around every revision-bound semantic
response and grants no build or mutation authority.

The explicitly injected [Project Revision Store
v1](PROJECT-REVISION-STORE-V1.md) may persist the exact canonical manifest and
source inputs of an already authenticated authority-neutral revision. Loading
independently replays the content-addressed inventory and rebuilds the ordinary
Project Phase-A/HIR subject; it is neither a serialized-verifier bypass nor a
default daemon cache. Its Unix root must be current-euid-owned, exact `0700`,
and host-exclusive against uncooperative same-principal mutation for the whole
invocation; its advisory lock coordinates cooperating callers only. Project
Manifest v1-v10 and Transport v2-v5 wire bytes remain unchanged.

Web publication inherits the scalar package's documented fresh-output,
caller-exclusive parent/new-tree contract.

A final held-input recheck follows publication. If it detects drift after one
complete package or executable was published, the operation reports `SPX-J103`.
The output may remain at its output path; callers must reconcile the retained
output with the current inputs and must never delete it automatically.

When a listed source imports a module that no listed source declares, the
Workspace Semantic Graph reports `SPX-G172` "target module is missing or
equals the caller module" at the `use`. The project loader keeps that code,
message, and span and adds a `help` line: when an unlisted `.spx` file in a
directory that holds a listed source declares the module, the help names that
file and the `sources` key (`` `src/util.spx` declares module `app.util` but is
not listed under `sources` in semaprax.toml; add it there ``); when no such file
exists, it says that no listed file declares the module; when the module
imports from itself, it says so. The scan reads at most 512 `.spx` files of at
most 1 MiB each, runs only after the build has already failed, and produces
advisory text only. Human and `--json` output carry the same `help`.
`tests/project_cli_v1.rs::unresolved_import_hint_names_the_unlisted_source_file`
is the gate.

| Diagnostic | Meaning |
| --- | --- |
| `SPX-J100` | Canonical manifest/path grammar rejection. |
| `SPX-J101` | A bounded Project v1 input limit was exceeded. |
| `SPX-J102` | Authentication or pre-publication held-input drift rejection. |
| `SPX-J103` | Post-publication held-input drift; reconcile the retained complete package, never delete it automatically. |
| `SPX-J117` | Native Rust callback admission rejected a selection, signature, identity, ordering, or ungranted effect. |
| `SPX-F106` | Project execution report verification rejected noncanonical, confused, out-of-bounds, or digest-invalid bytes. |

## Evidence and nonclaims

Focused local evidence covers canonical/hostile manifest input, exact held
source rechecks, closure selection, duplicate display names, linked native and
Wasm behavior, deterministic Web artifacts, Node consumption, and stable-ID
display rename preservation. Public Project Native Publication v1 adds
explicit create-new native publication evidence: CLI admission and exact output
naming, linked-entry execution, replay behavior, pre-publication drift
rejection before any output exists, post-publication `SPX-J103` uncertainty
that preserves the executable, existing-destination rejection, deterministic
entry C projections, and stable-ID display rename preservation. The required
focused commands are:

```sh
cargo test --locked -p semaprax --all-features --lib project::tests::
cargo test --locked -p semaprax --all-features --test project_cli_v1 -- --test-threads=1
cargo test --locked -p semaprax --all-features --test project developer_loop:: -- --test-threads=1
cargo test --locked -p semaprax --all-features --test project native_publication:: -- --test-threads=1
cargo test --locked -p semaprax --test project language_command_native:: -- --test-threads=1
cargo test --locked -p semaprax --test project_manifest_v1
cargo test --locked -p semaprax --test project backend_equivalence:: -- --test-threads=1
cargo test --locked -p semaprax-native-rust-interop --test project_sdk_cli
```

The additive local Project Native Rust SDK v1 evidence uses the manifest's
exact `web_exports` set as the generated Rust facade and binds the canonical
manifest, Project/workspace/graph revisions, every declared source fact, and
each export's declaration origin before invoking the existing SDK builder over
the already linked entry HIR. Its end-to-end gate builds and runs the
calculator Project through Web/Node and Rust consumers before and after the
opt-in daemon rename and explicit shutdown:

```sh
SEMAPRAX_REQUIRE_PROJECT_NATIVE_RUST_SDK=1 cargo test --locked -p semaprax --test project agent_transport_rename::project_rename_transaction_refreshes_the_exact_project_and_preserves_web_api -- --nocapture
```

The unpublished builder workspace binary exposes that same authenticated
route as:

```sh
cargo run --locked --offline -p semaprax-native-rust-interop \
  --bin semaprax-native-rust-sdk -- project \
  --manifest-path "$(pwd)/examples/calculator-project/semaprax.toml" \
  --output "/fresh/absolute/output"
```

Its exact-one options and canonical
`semaprax.project-native-rust-sdk-result.v1` result do not add a root
`semaprax build --target rust` route. Separately, the local browser harness
authenticates exact known-answer baseline and display-renamed Project subjects,
requires their exact six-function scalar ABI and six non-manifest generated
artifacts to remain byte-identical, and runs the unchanged calculator shell
against both plus the direct-source package.

That evidence is local only. It proves revision-bound stable-ID behavior, not
general whole-package byte equality across arbitrary changes, a root Project
CLI Rust target, an installed/public CLI, or
general Project/package/import/capability/aggregate/resource support.

The Project v1 matrix and its additive native publication/Project Rust SDK
lanes are exact-tag hosted green at v0.2.0 commit
`5f6fb9655fdec92c57ab71615cfd7bfa8cc76051`. The blocking Project Manifest jobs
passed on [Ubuntu](https://github.com/wavect/semaprax/actions/runs/33608662244/job/100195944533),
[macOS](https://github.com/wavect/semaprax/actions/runs/33608662244/job/100195941349),
and [Windows](https://github.com/wavect/semaprax/actions/runs/33608662244/job/100195908281),
and the complete Product Acceptance jobs passed on
[Ubuntu](https://github.com/wavect/semaprax/actions/runs/33608662244/job/100195951104),
[macOS](https://github.com/wavect/semaprax/actions/runs/33608662244/job/100195940394),
and [Windows](https://github.com/wavect/semaprax/actions/runs/33608662244/job/100195908639),
including `project/native_publication` and
the Project Native Rust SDK gate. This proves only the selected lanes at the
exact tag; it does not publish or promote Project-v8/v9/v10 packages. Project
v1 does not
claim general packages/dependencies, registry or network access, capabilities,
aggregate or resource composition, Project-authored or boundary-visible
generics, ordinary interface imports, an
admitted target for a declared Native Rust callback, or
`use type` edges, general multi-file compilation, native output
confinement or hostile-window no-clobber publication, cross-build executable
byte determinism, test discovery, component output, target execution through
the in-process runner, repository analysis, provenance, approval, or
production readiness. Exact-head hosted promotion for the developer loop is
limited to the bounded Transport-v4 workflow exercised by the Product
Acceptance jobs cited above.

## Additive Project Manifest v7 line-command profile

V7 preserves v1-v6 canonical bytes and adds exactly
`profile = "line-command-io.v1"`. It requires the existing
`argv-utf8+stdin-bytes.v1` input, one explicit `() -> bool` command stable ID,
and the sorted args-read, stdin-read, stderr-write, and stdout-write capability
inventory. Compiler-owned fallible `byte_range` and cumulative
`stdout_append`/`stderr_append` share an exact 65,536-byte output envelope and
publish both semantic transcripts only with a settled terminal result.

Range meaning selects Graph v20 when no later schema is required, and keeps
CleanupPlan v4. The committed line-filter's nonempty Shared Loan Plan selects
Graph v23 while retaining its exact byte-range and command-I/O facts.
Core-Wasm uses private invocation-local descriptors bound to an exact root
token, offset, and length; they are neither public pointers nor owned tokens.
The npm artifact is bound by
independently replayed `semaprax.project-npm-build.v6`. Cross-module imports may
add only `borrow Slice<u8>` parameters to an otherwise admitted monomorphic
signature whose result is a non-borrowing scalar.

Focused local evidence is `examples/spxgrep-lines-project` plus its interpreter,
native, and Core-Wasm/Node tests. It does not claim real-browser or multi-engine
execution, general streaming, files,
WASI, physical cross-descriptor atomicity, persistence, safe Windows npm
publication, registry publication, or exact-head hosted promotion.

## Additive Project Manifest v12 network-command profile

V12 preserves every v1-v11 canonical manifest and adds exactly
`profile = "network-command-io.v1"`. It requires one selected `() -> bool`
command, `input = "argv-utf8+stdin-bytes.v1"`, and the exact sorted capability
inventory `network.connect`, `network.read`, `network.write`,
`process.args.read`, `process.stderr.write`, `process.stdin.read`, and
`process.stdout.write`. The linked closure is replayed through the existing
Language Network I/O v1 Wasm admission before a Project snapshot is exposed.

`build --target native` emits the explicit TCP-provider command executable.
`build --target npm` and `build --target web` emit the independently replayed
`semaprax.project-npm-build.v11` package. Its browser-compatible JavaScript
surface takes an invocation-owned `semaprax.network-fixture.v1` provider; it
does not expose real sockets. `network-run --fixture` executes the same
manifest-selected command in the hosted interpreter with the Rust fixture
provider. The committed fixture is `examples/network-http-project`.

Focused local evidence is:

```sh
cargo test --locked -p semaprax --test project manifest_v12:: -- --test-threads=1
```

This profile does not admit the later hosted-provider TLS/listen operations or
the Rust structured-task runtime. Those APIs do not change Project v12, its
npm/Web fixture-v1 boundary, or its native ABI.

## Additive Project Manifest v13 HTTPS-command profile

V13 preserves every v1-v12 canonical manifest and adds exactly
`profile = "https-command-io.v1"`. It selects one `() -> bool` command,
`input = "argv-utf8+stdin-bytes.v1"`, and the exact sorted capabilities
`network.http`, `process.args.read`, `process.stderr.write`,
`process.stdin.read`, and `process.stdout.write`. Raw connect/read/write,
TLS-key, listen, and accept authority are deliberately absent.

The linker validates the selected closure under HTTPS Client I/O v1 and its
owned-byte capacity rules. `network-run --fixture` authenticates the project
and replays `semaprax.network-fixture.v3`; the committed example is
`examples/https-project`. Earlier Project and fixture versions retain their
exact parsing and authority.

Focused local evidence is:

```sh
cargo test --locked -p semaprax --test project manifest_v13:: -- --test-threads=1
```

Project v13 Core-Wasm and the replayable `semaprax.project-npm-build.v12`
carrier expose one `spx_https_get_v1` import backed by fixture v3. The generated
JavaScript package executes under Node and is browser-compatible without
granting ambient fetch or sockets. The native target emits and compiles the
same selected command as C11 linked with libcurl, using compiler-owned Mozilla
roots, TLS 1.2/1.3 validation, redirect and response bounds, HTTP/2 negotiation,
and HTTP/1.1 fallback. A live-fetch browser adapter, HTTP/3, cross-platform
libcurl provisioning, and multi-engine browser evidence remain separate
promotion work and fail closed rather than using Project v12’s raw-socket ABI.

## Additive Project Manifest v14 filesystem-command profile

V14 preserves every v1-v13 canonical manifest and adds exactly
`profile = "filesystem-io.v1"`. It selects one explicitly identified `() ->
bool` filesystem command, requires the exact sorted capabilities `fs.read` and
`fs.write`, and requires `web = []` (no web exports). The selected closure is
validated under [Filesystem I/O v1](FILESYSTEM-IO-V1.md), including its
relative logical-path grammar, operation and byte budgets, closed status
domain, create-new write semantics, and explicit invocation-owned
`FileProvider`.

The profile admits checked `std.fs` composition over the bundled
`std.io` Reader/Writer and `std.path.value` Path identities. Interpreter,
native callback, and injected Core-Wasm execution receive a provider selected
by the host for that invocation; the Project route grants no ambient
filesystem, process, network, home, or secret authority and creates no public
nominal filesystem descriptor or receipt. Directory traversal, metadata, atomic replacement,
and the remaining `std.fs` scope stay outside Project v14.

## Additive private Project Manifest v15 filesystem-command profile

Project v15 preserves the canonical Project v14 manifest and adds the private
`profile = "filesystem-io.v2"` selection. It selects one explicitly identified
`() -> bool` filesystem command, requires the exact sorted capabilities
`fs.read` and `fs.write`, and requires `web = []`. The selected source-only
closure is validated under [Filesystem I/O v2](FILESYSTEM-IO-V2.md), including
its additive metadata, listing, directory, removal, atomic-replacement,
root-path, and reserve-first accounting rules. V1 operations and Project v14
remain frozen and separate.

The profile consumes the bundled source dependencies `std.io` and
`std.path.value` through the `std/fs` package. Its command is private and has
no public web export, nominal filesystem ABI, receipt, or other public
interface. Interpreter, native, and injected Core-Wasm routes receive only an
explicit invocation provider; the profile grants no ambient filesystem,
process, network, home, or secret authority. This section records manifest
and admission ownership only; the admitted regression corpus is HOSTED GREEN without implying broader
provider or full-product completion.
