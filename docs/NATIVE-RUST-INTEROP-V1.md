# Native Rust Interoperability v1

Audience: maintainers, host integrators, and compiler contributors.

Status: implemented bounded profile; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md). Historical local,
authoring-time, ignored, device/simulator, or separately provisioned evidence
below retains its narrower scope; public promotion, registry publication and
broader product completion remain separately gated.

This current-host scalar bridge runs a safe generated Rust caller → selected
SEMAPRAX export → selected Rust-import callback → scalar result. It uses neither
Wasm nor a dynamic library. Callable v2/v3, the native loader and host,
`SPX-B104`, and existing wires/KATs do not change. A declared import selects
the additive `semaprax.graph.v25` projection; earlier Graph schema selections
and bytes remain unchanged.

## Source and semantic admission

The v1 callback source form is an explicitly identified Rust import:

```spx
@id("host.add")
import rust fn add(left: i64, right: i64) -> i64
    effects { host.math }
    failure status "host.math.v1";
```

Every native Rust import must end with an explicit `failure status "domain";`
or `failure infallible;` clause; omission rejects rather than silently choosing
a failure model. Parameters are 0–8 value-mode `i64`/`bool`; results are unit,
`i64`, or `bool` in the base profile. IDs are explicit, effects are sorted and selected, failure
domains are closed, and calls retain the distinct HIR kind
`NativeRustImportCall`. Selected exports are 1–32 explicit-ID,
non-entry, monomorphic scalar functions whose result is `i64` or `bool`; the
selected indexed profile also admits direct `Result<i64, i64>` pass-through.
`unit` is admitted only as a Rust-import result. Their acyclic transitive closure is at
most 256 functions and may reach only selected Rust imports. Calls from a
contract, including through a helper, are rejected. The generic agent context, review,
impact, and target-evidence projections still reject `SPX-G218` because each
omits import nodes by construction; the module Graph and the workspace/Project
graph represent these declarations under `semaprax.graph.v25`. Wasm rejects
`SPX-W114`; ordinary callable routes remain closed by `SPX-B104`.

## Inspect a manual Rust callback

Before implementing a host method, inspect its exact `@id` in the saved
SEMAPRAX source. For example, the Rust method `double` implements a
SEMAPRAX function named `twice`. Its sibling `adjust` can report a status.

```sh
semaprax context examples/calculator-rust/functions/math.spx host.adjust --max-bytes 2048
```

For a manual `import rust fn` without `from`, this query selects
`semaprax.native-rust-callback-context.v1`. The library entry point is
`rust_api_context::native_rust_callback_context_json`. A display name does
not select a callback. Project manifests and selected Rust API imports keep
their separate context routes. The CLI accepts only `--max-bytes` for this
view. The input must pass ordinary whole-module verification and resolution.
No Cargo invocation, host call, API index or SDK build is needed.

The JSON object binds `module` and the canonical graph `revision` to an
`interface_id`, `import_id` and source `name`. Each ordered parameter carries
its name, type identity, ownership mode and consumption on failure. The
result gives the graph type and ownership mode. The report includes
`effects`, `required_authority` and the full `failure` model. For example,
`host.adjust` requires `host.math` and has status domain `host.math.v1`.
These facts grant no authority.

`callers` lists distinct direct function and template IDs in ascending order,
including calls nested inside arguments. It reports source declarations,
without multiplying entries for generic instantiations or repeated calls.
`caller_count` counts all direct callers. Only a suffix of the list may be
omitted, indicated by `truncated`. The effective `budget.max_bytes` is the
smaller of the requested limit and 4,096. The CLI accepts the ordinary
context range of 2,048 through 16,777,216 bytes. `budget.used_bytes` counts
UTF-8 bytes including the envelope and excluding the final CLI newline.
If the mandatory facts cannot fit, the request fails with `SPX-G004`.
The bound applies to the reply. Verification still reads the complete input.

## Canonical documents and digests

Spec schema is `semaprax.native-rust-interop-spec.v1`, compact JSON plus one LF,
with ordered keys `schema,module,source_revision,target,exports,imports,
capabilities,limits,nonclaims`. Descriptor schema is
`semaprax.native-rust-interop-descriptor.v1`, with ordered keys `schema,module,
source_revision,hir_digest,target,status_domains,abi,exports,imports,limits,
nonclaims`. Bundle schema is `semaprax.native-rust-interop-bundle.v1`, with
ordered keys `schema,descriptor,files,toolchain,limits,nonclaims`.

Digest domains are:

- `semaprax.native-rust-interop.source-revision.v1\0`
- `semaprax.native-rust-interop.hir-digest.v1\0`
- `semaprax.native-rust-interop.spec-digest.v1\0`
- `semaprax.native-rust-interop.descriptor-digest.v1\0`
- `semaprax.native-rust-interop.call-contract.v1\0`
- `semaprax.native-rust-interop.capabilities.v1\0`
- `semaprax.native-rust-interop.bundle-digest.v1\0`

The target row is `triple,pointer_width,endian,panic_strategy,thread_policy` and
admits only the exact current host, 64-bit little-endian, unwind, same-thread
profile. Call contracts use u64-BE length framing and bind direction, persistent
ID, source parameter names and scalar types, result, sorted effects and
capabilities, exact status domains/ordinals including semantic 65533, host
65534, and adapter 65535 where required, complete ABI row, and target.

Current-target selection uses the builder's compiled target facts, not merely
its CPU and operating system. The shared selector requires 64-bit pointers,
little endian, an empty disambiguating ABI, and the exact vendor/environment:
`unknown`/`gnu` for Linux, `apple`/empty for macOS, or `pc`/`msvc` for Windows.
The private Phase-A target profile retains x86-64 and AArch64 for those three
families. Public scalar and owned-data SDK publication retain the narrower five
targets, excluding AArch64 Windows because its archive tool plan is not frozen.
Musl, GNU Windows, x32, big-endian, and mismatched vendor/ABI configurations do
not inherit another target's identity. They fail through existing unsupported
target errors before staging. This is a pure compile-time selection rule, not
runtime host discovery, cross-compilation support, or toolchain attestation;
the later held-tool checks and existing panic/thread policies remain separate.
Rust `cfg` facts do not authenticate the raw Cargo `TARGET` spelling or a custom
target specification. Specifications sharing the admitted facts are
indistinguishable here; no custom-target support is claimed.

Limits are fixed: exports 32, imports 32, parameters 8, closure functions 256,
status domains 64, effects 64, identifier bytes 128, source bytes 16,777,216,
spec bytes 1,048,576, descriptor bytes 1,048,576, generated C bytes 4,194,304,
generated header bytes 1,048,576, combined generated Rust bytes 4,194,304,
manifest bytes 1,048,576, cumulative builder bytes 33,554,432, JSON depth 8,
semantic expression depth 512, call depth 32, bridge crossings 4,096, and
unexpected inventory entries 0.

## ABI and status

The generated C ABI is version 1, calling convention C. `spxnr_status_v1` is a
u64: code bits 0–31, class 32–39, retry bit 40, reserved zero bits 41–47, and
domain ordinal 48–63. Zero is success. Ordinal 65533 is
`semaprax.native-rust-semantics.v1`, 65534 is host, and 65535 is adapter;
selected status domains occupy sorted ordinals 1..N. Semantic codes are neg/add/
sub/mul/div/rem = 1..6 and invalid shift count = 7. Contract pre/post codes
are 1/2. Regenerate the C and Rust sides together because an older decoder
rejects semantic code 7. Results are caller-owned,
uninitialized, and written only after complete success.

Context `SPXNRCTX1` stores ABI version, size, userdata, imports-table pointer,
capability digest, call depth, and zero reserved word. `SPXNRIMP1` stores version,
size, and callbacks in descriptor order. C validates pointer alignment,
versions, sizes, bool 0/1, callback presence, capability digest, depth, result
pointer, and status canonicality. The safe Rust wrapper enforces the call budget,
same-thread ownership, and non-reentrant use before effects. The generated bridge never formats, returns, or
stores a caught panic payload and forgets it before the FFI return; no unwind
crosses FFI. Output from a caller-installed process-global panic hook is outside
the bridge's authority and is neither suppressed nor claimed. No allocator
crosses the boundary.

Generated safe Rust defines `NativeRustImports`, `NativeRustImportResult`,
`NativeRustStatusClass`, `NativeRustCapabilities`, `NativeRustBridge`, and the
closed call errors. The bridge is opaque, non-Clone/non-Debug, !Send/!Sync,
same-thread, and has no host/raw-context escape. A private sibling FFI module is
the only generated unsafe quarantine.

## Build and publication authority

Private A is pure:
`prepare_native_rust_interop(&Program,&[u8]) -> PreparedNativeRustInterop`.
Its cumulative authority is reserved before phase entry. Pre-resolution HIR,
cleanup inventory/plan, TypeFacts, post-HIR fact construction, the five
renderers, Descriptor replay, and the independent C-expression replay have
named retained-versus-scratch envelopes, iterative depth-bounded traversals,
observed high-water gates, and exact/minus-one entry tests. Persistent facts
and final artifact sinks are charged separately from sequential scratch; the
Spec allocation is transferred rather than charged twice. These are local
bounded-memory facts for this private preparation path, not a general compiler
allocation or no-allocation claim.

Private B calls A once. `RUSTC` must name an explicit absolute discovery
executable; that executable may only run the frozen bounded sysroot query and
produces no accepted artifact. B independently opens the reported sysroot and
its exact `bin/rustc`/`bin/rustc.exe`, rejects path indirection, requires that
direct compiler to reproduce the same held sysroot, validates its version, and
admits Rust artifacts only through the distinct held-direct-rustc authority.
Clang is independently held. One exact pre-effect process arena is consumed by
the four discovery/version operations and eight build/link/run operations. On
Windows its attribute-list size is queried once before effects, capped,
aligned, reserved before allocation, and rechecked on every use. Windows also
requires a frozen absolute `SEMAPRAX_VCTOOLS` root and the exact verified
`SEMAPRAX_LINKER` beneath its `bin\Hostx64\x64` directory, prepares
`-Xmicrosoft-visualc-tools-root <root> -fuse-ld=link`, and holds and rechecks
the linker around both Clang links without adding `PATH` to the child
environment. Private B
exactly replays Descriptor and Manifest bytes, and generates
header/C/safe-Rust/private-FFI artifacts with independent ordered exact-byte
consumers. Prepared invocations bind the admitted current-host target spelling,
including underscore-bearing target components, while rejecting other
punctuation. The four required `rustc -vV` fields share one preallocated
65,536-byte fixed-capacity store; parsing is no-growth and its retained capacity
is transferred exactly into Phase B rather than reserving four independent
maximum strings. The canonical Spec input and all six outputs reject every-byte
substitution, deletion, insertion, and truncation. One fixed-target fixture pins
the byte length and independently recomputed raw SHA-256 of Descriptor, Manifest,
header, C, safe Rust, and private FFI; it additionally pins the existing protocol
domain digests for Descriptor and Manifest. It compiles strict C and Rust,
statically links the object with the frozen Linux native-static library tail
when applicable, executes the round trip, then publishes a create-new exact
inventory.
There is no dylib, loader, symbol lookup, network, CLI, or public execution
surface.

### Trusted native preparation boundary (RI-11)

The RI-04 checked scalar binding-plan seam is deliberately inert. It replays
an RI-03 index, requires the selected package name, version, source digest,
target, and feature digest, and selects one supported item. The scalar plan
retains the persistent Semaprax import ID separately from the Cargo alias,
package instance, index digest, and Rust path. Its physical symbol is a
domain-separated SHA-256 of length-framed package, index, target, item,
signature, and import identity fields, avoiding alias/version and keyword
normalization collisions. `SPX-B140`–`SPX-B148` are source-located selection
diagnostics for wrong declaration kind, unavailable item, identity drift,
alias/path mismatch, unsupported receiver or item kind, unsupported signature,
signature disagreement, malformed index, and extractor setup respectively.
`SPX-B149` rejects an ambiguous or malformed captured rustc diagnostic;
`SPX-B150` maps a generated-wrapper trait-bound error, `SPX-B151` an
unavailable item or feature, and `SPX-B152` a lifetime requirement to the
selected `.spx` import span. The original rustc code, message, and rendered
detail remain in the report.
This seam admits receiver-free `fn` signatures with up to eight `i64` or
`bool` value parameters and `()`, `i64`, `bool`, or exact
`core::result::Result<i64, i64>` results. A selected index
record is discovery data; this plan cannot execute or validate the actual
Rust crate. The private RI-04 scalar adapter rechecks a retained plan against
current checked HIR at Phase A, requires its target to equal the selected
native target, and renders a safe Rust trait implementation with a typed
function pointer to the selected crate item. A stable Rust compile of that
generated code must agree with the actual crate signature before the private
C bridge can call it. Its local execution fixture observes a result from a
real Rust crate through the Semaprax export, rejects a flipped result, and
refuses a wrong-type crate at compile time. The narrow public
`build_indexed_scalar_native_rust` route checks source and HIR, exact replayed
index/package/alias/target/feature/compiler identity, and caller-supplied
package source bytes before private A+B publication. It returns bounded
generated adapter source and its digest with the inner bundle's manifest
digest. That adapter is caller-held: this route does not retain crate bytes
through stable compilation, publish adapter bytes in the authenticated bundle,
or expose a supported source-import callable package. The physical fixture
compiles and runs the returned adapter against a local Rust crate.

The separate `build_indexed_scalar_native_rust_sdk` route accepts one exact,
UTF-8, dependency-free Rust source file of at most 65,536 bytes for the
selected package. It binds those bytes to the replayed index package-source
digest and binds the selected stable rustc header to the held Phase B rustc
version before compilation. Phase B embeds the exact source with the generated
typed scalar adapter in its Rust harness, so signature disagreement prevents
publication. Phase C embeds the same source and adapter in `src/lib.rs`, whose
bytes are bound by the SDK manifest, and exposes `indexed_scalar_sdk` with the
ordinary capability admission and generated export methods. This profile has
no Cargo dependency resolution, build scripts, macros, attributes, imports,
multi-file modules, external paths, or general Rust type ABI. Admission rejects
syntax that could read unbound build inputs. Its physical package round trip is owned by
the focused `indexed_scalar_sdk_publishes_compiled_adapter_and_refuses_signature_drift`
regression; broader Rust ecosystem imports remain outside this profile.

The additive `build_indexed_scalars_native_rust_sdk` route accepts 1–32
explicit `IndexedScalarSelection` values, each naming a persistent import ID,
exact replayable index, package identity, and self-contained source bytes.
Selections must exactly cover the requested imports; an alias cannot name
conflicting package instances, and all selections must name the same held
stable compiler. Each source retains the 65,536-byte bound above. Admission
checks every index and source before build effects. Phase A verifies all plans,
Phase B compiles one complete generated trait implementation, and the package
embeds one source module per alias plus an automatically implemented host.
The package exposes the same `indexed_scalar_sdk` constructor and per-selection
index/source/physical-symbol facts in `SEMAPRAX_RUST_API_SELECTIONS`; its
profile constant is `semaprax.native-rust-indexed-scalars.v1`.
Selections and package output are ordered by persistent import ID, so caller
selection order does not change their bytes. Two explicit versions of one
package can expose the same Rust item through different aliases, including a
Rust keyword emitted as a raw identifier. The existing singular route retains
its generated package format and bytes. The owning harness selectors are
`indexed_multiple_replays_exact_selections_and_preserves_roundtrip_identity`
and `indexed_multiple_sdk_executes_two_versions_keyword_alias_and_negative_control`.
The latter compiles and executes both selected implementations, requires a
flipped second result to fail the consumer assertion, checks reversed-order
package identity, and refuses signature and source-byte drift before
publication. This remains the bounded embedded-source profile, without Cargo
package discovery or general dependency compilation.

The additive `build_indexed_project_native_rust_sdk` route accepts explicit
`IndexedProjectScalarSelection` rows with a canonical Project source path,
exact source bytes, and a selected index/package input. The authenticated
Project loader compares those bytes with its held files, then binds generated
signatures through the shared workspace frontend before linking and HIR
validation. Its frontend cache context includes every selection field; changed
index/signature/receiver facts invalidate parsed and checked reuse even when
source text is unchanged. The linked public import set must exactly match the
selections. Project Phase A verifies the binding plans, Phase B compiles the
selected implementations, and ordinary Project publication and final held-file
rechecks remain authoritative. Source files are never rewritten.

Selected imports add `indexed_rust_imports` to retained Project/workspace
projections and select their respective semantic-graph v5 schemas. Each row
carries the persistent ID, source path, Rust path, selected index digest,
receiver, result, effects, and failure domain. Older graphs retain their exact
schemas and bytes. These facts grant no execution authority; ordinary checking,
legacy Project loading, and managed `ACTIVE` snapshot admission do not infer
selections. The physical
`indexed_project_rebinds_graph_and_executes_authenticated_package` regression
checks the Project route, source/metadata drift, graph/cache rebinding, and a
real package round trip whose changed Rust result fails the consumer assertion.

An indexed declaration may now write `from "alias::path"` between its result
and `effects` clauses. The parser and canonical formatter preserve that exact
source selection; checked HIR retains it separately from the persistent import
ID. The module Graph selects `semaprax.graph.v52` and records `rust_path` on
import nodes. An unqualified or malformed path fails with source-located
`SPX-B143`. The existing scalar callback SDK rejects these declarations before
adapter generation. Ordinary native, Wasm, and interpreter paths retain their
existing refusal. This source form alone does not select a dependency or grant
any execution authority.

An opt-in short form writes `import rust selected fn local_name from
"alias::path"` followed by the same `effects` and `failure` clauses. It omits
authored parameters and result. Ordinary `check` refuses this unbound form
with source-located `SPX-B147`. The indexed scalar builder replays the selected
RI-03 item, checks package/alias/target/feature/compiler identity and scalar
receiver-free signature, and fills the AST parameter/result types before
verification, HIR resolution, and code generation. Canonical formatting keeps
the short declaration; the bound module Graph selects `semaprax.graph.v53`,
records the selected index digest and path separately from the persistent
Semaprax import ID, and leaves v52 bytes unchanged for authored signatures.
Only the indexed builder can admit this form; ordinary Wasm and interpreter
routes still refuse it.

The scalar selected-import profile also admits one receiver-bearing inherent
method shape: a public `&self` method whose remaining arguments and result are
admitted scalar values. The first Semaprax `i64` argument constructs a
temporary receiver through the selected Rust type's `From<i64>` implementation;
the held stable compiler checks both that construction and a typed
`fn(&Receiver, ...)` method pointer. The temporary is never carried across the
C ABI. Bound HIR retains `shared` receiver mode, and Graph v54 records it with
the index digest. Mutable, owned, trait, and inaccessible methods, as well as
non-scalar method arguments and results, fail before invocation. This
projection does not claim a persistent Rust object or borrowed ownership
across calls.

Selected reference signatures remain outside the callable scalar profile.
Source-located `SPX-B145` identifies the specific missing rule for borrowed
text or bytes, exclusive loans, returned owner-bound views, returned views
without an owner relation, higher-ranked lifetimes, pinned references,
interior mutability, and raw-pointer provenance. These diagnostics classify
selected metadata only; they do not construct a live loan or authorize a Rust
reference. RI-06 must bind an invocation loan to verified HIR and enforce its
runtime scope before admitting those signatures.

The selected indexed profile admits the exact receiver-free Rust return shape
`core::result::Result<i64, i64>` as a direct pass-through Semaprax export. Its
tagged C carrier has a zeroed seven-byte reserved field, tag 0 for `Ok(i64)`,
and tag 1 for `Err(i64)`. Generated safe Rust returns the nested type
`Result<Result<i64, i64>, NativeRustCallError>`: Rust `Err` remains a domain
value, while a refused bridge call, host failure, panic, or contract failure
occupies the outer error. Bound Graph v55 records this Result identity without
changing earlier graph profiles. Result parameters, other Result type shapes,
and Match/Try in the native scalar closure remain refused. Those operations
require a separately verified native lowering; the compiler can still check
and graph their Semaprax source.

Rich Rust bindings use a separate `semaprax.trusted-native-profile.v1`
preparation boundary. A profile binds three opaque, exact byte inputs: the
selected binding plan, crate/index identity, and build-tool identity. They are
length framed under the profile domain with the acknowledged, canonical effect
contract and selected build policy. Changing any of the three input bytes
changes the profile digest and requires a fresh maintainer admission. A hash
binds identity; it neither verifies the Rust implementation nor grants build
or execution authority.

The profile accepts either an `Opaque` effect contract or an explicit
`Audited` contract. Metadata, docs, a package name, or a hash select only
`Opaque`: they yield no execution grant, including an empty grant, and cannot
enter the generated adapter. An audited adapter or stronger execution boundary
may select `Audited`; its canonical effect list is then a conservative
maintainer assertion. This makes an empty audited effect set an explicit
decision rather than the default interpretation of absent metadata.

An `Audited` profile keeps the effect list separate from each
`NativeExecutionGrant`: a grant names only a sorted subset of the acknowledged
effects and binds the admitting profile digest. Generated adapter dispatch
checks both the matching profile and every required capability before entering
the Rust callback. A failure has no callback entry. This is a Semaprax dispatch
gate; same-process Rust remains able to use any authority already available to
it, so the profile never describes arbitrary native code as pure,
deterministic, replay-safe, contract-safe, or syscall-confined.

Build policy is displayed with one of these exact disclosures:

- `StrictDenyExecution`: build scripts and proc macros are denied before Cargo
  can execute them.
- `EnforcedSandbox`: build scripts and proc macros require an enforced sandbox;
  no runner is currently available, so authorization refuses before execution.
- `TrustedHost`: build scripts and proc macros run with trusted host authority.

The trusted-host policy is never represented as confinement. `cargo --offline` only
affects dependency acquisition and cannot by itself confine a build script or
proc macro. The reusable boundary exposes distinct errors for malformed or
noncanonical effect metadata, undeclared requested capability, a grant/profile
identity mismatch, and a missing per-call capability. Higher UI and CLI routes
must preserve those distinctions from unsupported APIs and missing tools.
The trusted-native errors and dispatch errors now render through the ordinary
`Diagnostic` host type with fixed, path-free messages and distinct codes. A
safe-signature Rust callback that writes a file, changes process-global state,
and attempts a loopback socket connection is a negative control: a metadata
purity claim leaves it opaque and refuses its grant before callback entry; a
direct positive control proves that exact callback has all three effects.

This preparation boundary is additive and does not yet admit arbitrary Cargo
metadata into the v1 scalar SDK path. RI-01 binding-plan bytes are compiler
input only until a caller explicitly creates a trusted-native profile and a
separate caller supplies a matching dispatch grant.

The rich Cargo build entry point now requires a typed `NativeBuildAuthority`
created from that profile, the exact prepared closure bytes, binding plan, and
tool identity. `StrictDenyExecution` and `EnforcedSandbox` yield no authority;
the latter reports that no enforcing runner exists. `TrustedHost` yields an
authority whose disclosure states full host trust, and the build entry point
rechecks its prepared closure identity before starting Cargo. This is a host
acknowledgement of exact supplied bytes, not a proof that arbitrary Cargo
descendants are confined or that filesystem inputs cannot drift unless the
embedding host holds and rechecks them.

Trusted-host build admission also snapshots the bounded workspace, Cargo home,
`Cargo.lock`, Cargo config when present, and the direct Cargo and rustc image
bytes. It recomputes that snapshot immediately before spawning Cargo and
refuses source, lock, config, or tool drift. The workspace must fit 4,096 files
and 128 MiB of retained input bytes. The generated target directory is excluded
from the source snapshot; an included build input must live elsewhere in the
prepared workspace. This replay is not a race-free filesystem handle protocol
or OS confinement, and descendant linker images selected through `PATH` remain
outside the direct-tool byte check.
File reads use opened handles and compare pre-read, held, and post-read file
identity and metadata. Cargo command preparation is followed by one final
snapshot replay before spawn. A test changes source after command preparation
and proves refusal before Cargo entry. A concurrent replacement after that
last replay remains outside this path-based profile's guarantee.

This direct-image policy closes ordinary rustup-launcher indirection. It does
not claim provenance for the selected compiler sysroot, dynamically loaded
libraries or backends, or arbitrary descendants. The configured Visual C++
tools root selects Clang's MSVC toolchain and its linker is path-bound and
drift-checked, but the current share mode does not prove the
exact descendant image under a same-path replacement race. The explicitly
configured discovery executable is trusted only to nominate the direct
compiler that is then independently held and exercised.

Every owned build stage is continuously represented by the directory authority
returned when it was created. Settlement uses only the opaque exact-inventory
discard operation. Identity, reparse/symlink, or inventory disagreement stops
deletion, preserves any foreign sentinel, and leaves inert residue for external
recovery. Exact success/failure-path settlement evidence remains a promotion
gate. The safe facade and system quarantine expose no generic or recursive
path-delete operation.

The shared Windows directory publisher's legacy rename fallback now explicitly
zeros its replacement-policy field when switching from the extended flags
layout. Retries, result mapping, prepared capacity and close behavior stay
unchanged. Forced-fallback field inspection and native collision fixtures are
implemented; this correction is not covered by the historical hosted
runs above. See the [publication correction contract](NEW-PROJECT-PUBLICATION-V1.md)
for the exact API-layout distinction and nonclaims.

Windows promotion additionally requires executable tests for zero and small
stdout at normal EOF, silent deadline expiry, descendant-held stdout without
overflow, one-character/reserved-DOS/case-folded names, and injected image,
Job assignment, resume, terminate, wait/query, pipe-peek, and pipe-read
failures. Every ordinary error must retain its sticky code only after proven
leader-and-Job quiescence. An unprovable settlement must fail-stop before any
later tool or publication action. Source inspection and non-Windows cfg-off
compilation do not satisfy this hosted gate.

The six manifest file rows are `descriptor.json`, `module.c`,
`semaprax_native_rust_interop.h`, `semaprax_native_rust_interop.rs`,
`semaprax_native_rust_interop_ffi.rs`, and `module.o`/`module.obj`, sorted. The
directory additionally contains `semaprax.native-rust-interop.json`. The
manifest never hashes itself.

## Preview a single-source Rust SDK

The unpublished builder crate exposes
`preview_native_rust_sdk(source, source_path, NativeRustSdkOptions)`.
This Rust API labels diagnostics with the logical path and accepts the same
source, explicit selections and current-host profile as the ordinary
single-source builder. It checks the source, canonicalizes selections,
prepares Phase A and replays its descriptor in memory. It needs no output
path, filesystem access, external tools or host execution.

On success `NativeRustSdkPreview` contains the module, canonical source
revision, descriptor digest, target triple, validated capabilities and
stable-ID-ordered exports and imports. Each export includes the encoded
method signature and optional direct and borrowing callback signatures.
Each import includes the encoded trait declaration, optional failure domain
and optional field with both `Functions` and `Callbacks` bounds. The same
renderers and omission rules apply during package generation. For example,
an ambiguous import tail suppresses ordinary host fields for every import.
The [calculator example](../examples/calculator-rust/README.md#preview-the-selected-api-from-rust)
shows the mixed case.

The preview returns no bodies or executable handles. It does not check
tool availability, linking, publication paths or consumer code. Its owned
data grants no permission to build or call a host. Publication takes the
original inputs again and performs its own checks. Projects, indexed
bindings and owned-data packages are outside this preview.

## Preview a Project Rust SDK

`preview_project_native_rust_sdk(manifest_path: &Path)` returns
`Result<ProjectNativeRustSdkPreview, Vec<Diagnostic>>` for the same
non-indexed Project v1 inputs as `build_project_native_rust_sdk`.
It reads the authenticated Project snapshot, derives and verifies the
canonical subject and uses the linked program for bounded Phase A.
Descriptor replay checks the module, subject digest, current target and
canonical selection before rendering the same signatures described above.
The snapshot is rechecked before a successful return. A Project profile
retains the standalone builder's `SPX-J114` refusal.

Run `semaprax-native-rust-sdk preview-project --manifest-path <path> [--json | --rust-host | --rust-callbacks | --rust-state | --rust-named | --call-plan | --rust-api]`.
The manifest and linked program determine the selections. The default text
appends the Project and workspace revisions, subject digest and descriptor
digest to the signature listing. JSON uses
`semaprax.project-native-rust-sdk-preview.v1` with `capabilities`,
`descriptor_digest`, `exports`, `imports`, `module`, `project_revision`,
`schema`, `subject_digest`, `target_triple` and `workspace_revision`.
The two revisions identify the Project and its workspace separately.
The subject is target-neutral and the descriptor binds the current target.
There is no single `source_revision`. The Rust template modes emit the same
fail-closed stubs as the single-source command. Repeated or conflicting
options, source selections, index inputs and output paths are usage errors
(`SPX-B112`, exit 2). Admission failures return exit 1 with empty stdout.

Preview neither discovers tools nor runs linked code. It publishes no
package and grants no import capabilities. A later build reauthenticates
its inputs and must still satisfy tool, linking and publication checks.

## Preview the generated Rust API

Use `preview --rust-api` or `preview-project --rust-api` to look up the
Rust names for a verified selection before building a package. This
read-only view starts with `Rust API <module> <target> sha256:<hex>`.
The digest identifies the descriptor. The next line lists capabilities
in brackets. Export lines precede import lines, each group in stable ID
order. See the [calculator output](../examples/calculator-rust/README.md#look-up-rust-names-before-building).

- Each export gives its ID, [named argument struct](#named-arguments),
  fields, result type and [batch function](#batch-calls). For a bound
  of three crossings per call, `crossings<=3 fresh<=1365` means a fresh
  SDK can cover 1,365 calls within its 4,096 crossings. When the
  [call plan](#preview-argument-names-and-crossing-bounds) gives a null
  bound, the line ends with `crossings=? fresh=?`. Preview reserves
  no crossings.
- Each import gives its ID, callback field, argument struct, fields,
  result type and either `failure=status(<domain>)` or `failure=infallible`.
  If short names collide, every import uses `QualifiedCallbacks.<encoded>` and
  `callback_args::<encoded>` under the [qualified naming rules](#imports-that-share-a-name).
- Fields use generated Rust names in parameter order, as in
  `{left:i64, right:i64}`. Empty structs appear as `{}`.

The Rust functions `preview_native_rust_sdk_rust_api` and
`preview_project_native_rust_sdk_rust_api` take the same arguments as
their [call plan counterparts](#preview-argument-names-and-crossing-bounds)
and return `Result<String, Vec<Diagnostic>>` without a trailing LF.
The CLI appends one LF.

## Preview argument names and crossing bounds

Both scalar preview commands accept `--call-plan`. They emit one compact
JSON object and LF. The Rust functions
`preview_native_rust_sdk_call_plan_json` and
`preview_project_native_rust_sdk_call_plan_json` take the corresponding
preview arguments and return `Result<String, Vec<Diagnostic>>` without
the LF. The existing text, host module and signature JSON formats are
unchanged. See the [calculator example](../examples/calculator-rust/README.md#check-capacity-before-calling-rust).

The schema is `semaprax.native-rust-sdk-call-plan.v1`. Its `module`,
`target_triple`, `capabilities` and `descriptor_digest` identify the same
verified selection as the signature preview. A single source also has
`source_revision`. A linked Project has `project_revision`,
`workspace_revision` and `subject_digest`. No helper bodies appear.

- `exports` and `imports` follow stable ID order. Each row gives the
  `id`, `result` wire type and ordered `parameters`. A parameter gives
  the generated Rust position (`rust`), exact source name (`source`)
  and wire `type`. Treat source names as data. Use the generated signature
  for Rust syntax. Imports include `failure_domain`, null if infallible.
- `crossing_limit` is 4,096. An export's `crossings_upper` includes one
  Rust entry and one for each possible Rust callback. The analysis walks
  verified scalar bodies. It counts every call's arguments and adds a
  helper's callback count at each occurrence. Calling a helper internally
  costs no extra entry. Contracts cannot reach Rust imports. The selected
  graph is acyclic and loops are outside this profile.
- The sum includes both branches and both lazy operands. This can
  overestimate a path. A sum above the SDK limit yields JSON `null`.
  It means the analysis cannot certify a sufficient budget for this
  export. A particular invocation may still fit.
- Use the plan for estimates. The [generated preflight](#check-capacity-before-dispatch)
  checks the bound for the actual SDK at the call site. A preview
  reserves nothing and grants no capabilities.

## Check capacity before dispatch

Non-indexed scalar source and Project SDKs generate a `preflight` module.
Each export gets its encoded name and, when eligible, the same short name
as the SDK method. Supply the mutable SDK first, followed by the usual
arguments. For example, `preflight::apply(&mut sdk, 20)` checks the bound
for [calculator.apply](../examples/calculator-rust/functions/math.spx).
The builder carries bounds from the verified call graph into the facade
in stable ID order. The package digest covers these functions. No client
estimate or saved preview enters the build.

The return type is `Result<T, preflight::PreflightError>`. Two errors
guarantee that the wrapper did not enter the export, run a callback or
consume a crossing.

- `Insufficient { required, remaining }` gives the conservative upper
  bound and the current capacity, both as `u32`. Equality permits entry.
- `Inconclusive` means the builder could not certify a bound within
  4,096 crossings. Both refusals can occur on a path that would fit.

Otherwise the wrapper calls the ordinary checked method once. Only
actual crossings count. `Call(NativeRustSdkCallError)` preserves the
method error. Host effects may already have occurred. There is no
rollback, automatic retry or guarantee of contract or host success.
Existing SDK methods remain available with their original behavior.
The [boundary regression](../scripts/opt3466.sh) checks a full bridge
and an inconclusive estimate in the same generated package.

### Checked callbacks

Non-indexed scalar source and Project SDKs generate `checked_callback`
with the same encoded export names and eligible short aliases as
`preflight`. For the [mixed calculator](../examples/calculator-rust/README.md#check-capacity-for-each-iterator-item),
`checked_callback::apply(&mut sdk)` returns
`impl FnMut(i64) -> Result<i64, preflight::PreflightError> + '_`.
The closure borrows the SDK exclusively and accepts the export's positional
arguments in descriptor order. A zero-argument export yields `FnMut()`.

Creating the closure reserves no crossings. Each invocation delegates to
the corresponding `preflight` function using the current budget. The
ordinary `sdk.apply_callback()` forwards directly to the SDK method and
can exhaust capacity after a host effect. A checked callback's
`Insufficient` or `Inconclusive` refusal prevents dispatch for that
invocation only. Earlier effects persist, and `Call` can still report
a failure after dispatch.

### Named arguments

Non-indexed scalar source and Project packages expose a `named` module.
Every selected export has a public struct under its encoded method name
and the same short alias as the preflight function when one is available.
Use braces even for zero arguments. For example,
`named::divide { right: 2, left: 84 }.call(&mut sdk)` returns `Ok(42)`
in the [calculator example](../examples/calculator-rust/README.md#pass-arguments-by-name).
The equivalent encoded name is `named::spx_calculator_dot_divide`.

The struct takes one field per parameter in the replayed descriptor.
A name starting with an ASCII letter and containing only ASCII letters,
digits and underscores passes through when it is a plain Rust identifier
admitted by the SDK. Rust keywords, `union`, `macro_rules`, `raw`, `safe`,
`auto`, `default`, names starting with `spx_` and other rejected spellings
use `spx_` followed by lowercase hexadecimal UTF-8 bytes. For example,
`dyn` becomes `spx_64796e`, and a literal `spx_64796e` becomes
`spx_7370785f363437393665`. Renaming a parameter changes its Rust
field even if the stable export ID and positional types stay the same.

Construction only stores the values. The consuming `call` method reads
them in descriptor order and invokes the encoded preflight function on
the supplied SDK. It returns the same `Result<T, preflight::PreflightError>`
and makes no extra crossings. Insufficient capacity or an inconclusive
bound prevents dispatch. A dispatched call can still fail after effects.
Existing positional methods remain available. The outer facade and
package digest include the new module. The private ABI stays unchanged.

In local macOS SDKs generated at `b0c3b8448`, the named module
occupies 2,518 of 16,641 bytes of `src/lib.rs` for the six-export
calculator, both standalone and linked. It occupies 463 of 10,549
bytes for the single-export mixed callback example. These are source
sizes from a builder linked against the `53471376b` compiler library.

### Batch calls

Non-indexed scalar source and Project SDKs expose `batch::<export>`
under the same encoded names and eligible aliases as `preflight`.
Pass one mutable SDK and a borrowed slice of [named arguments](#named-arguments).
The [calculator example](../examples/calculator-rust/README.md#batch-calls)
returns `Result<Vec<i64>, batch::BatchError<i64>>`.

An empty slice always succeeds with an empty vector. For a nonempty
slice the SDK checks capacity before allocating results or dispatching.
It divides the remaining crossings by the verified upper bound per call,
rounding down. The two capacity errors consume no crossings.

- `Inconclusive` means the export has no certified bound within the limit.
- `Insufficient { requested: usize, maximum: u32 }` gives the slice length
  and how many calls the current budget can guarantee. Equality fits.

The SDK dispatches ordinary checked calls in slice order and charges only
actual crossings. Success returns all results in order. The first failure
stops dispatch and returns `Call { completed: Vec<T>, error: NativeRustSdkCallError }`
with the successful prefix and the original error. Even the failing call
may have changed host state. The SDK neither rolls back effects nor retries.

#### Reuse a result slice

The same non-indexed scalar source and Project SDKs expose
`batch_into::<export>(&mut sdk, &items, &mut output)` with the same encoded
names, aliases and named arguments as `batch`. Pass an initialized
`&mut [T]` for the export's result type. The function returns
`Result<(), batch_into::BatchError>` without allocating a result vector.

The SDK first checks the output length. A short slice returns
`OutputTooShort { requested: usize, available: usize }` with the input
and output lengths. Empty input always returns `Ok(())`. Otherwise the
same whole-batch capacity check can return `Inconclusive` or
`Insufficient { requested: usize, maximum: u32 }`. All three refusals
leave output untouched, consume no crossings and make no host calls.

Each checked call writes its result only after success, in input order.
On success, `output[..items.len()]` holds the results and any extra slots
retain their values. On `Call { completed: usize, error: NativeRustSdkCallError }`,
`output[..completed]` holds the successful prefix and `output[completed..]`
is unchanged. The error is the original call error. Actual crossing charges
and host effects still apply, including those of the failing call.

## Public Native Rust SDK v1 Phase C

The unpublished builder crate exposes the narrow Rust API
`build_native_rust_sdk(source, source_path, NativeRustSdkOptions, output)`.
It constructs the existing canonical private Spec internally, invokes unchanged
private A+B exactly once, and publishes a fresh local generated Cargo package.
The generated package is named `semaprax-generated-native-rust-sdk`, is not
registry-publishable, and fixes this nine-file inventory. A standalone source
build has no Rust dependencies; a scalar Project build carries the exact
`[rust-dependencies]` declared by its authenticated Package Manifest as
specified by [Project Dependencies v1](PROJECT-DEPENDENCIES-V1.md):

- `Cargo.toml`
- `build.rs`
- `src/lib.rs`
- `src/semaprax_native_rust_interop.rs`
- `src/semaprax_native_rust_interop_ffi.rs`
- `native/libsemaprax_native_rust_sdk.a` on Unix or
  `native/semaprax_native_rust_sdk.lib` on Windows
- `native/descriptor.json`
- `native/semaprax.native-rust-interop.json`
- `semaprax.native-rust-sdk.json`

The outer manifest schema is `semaprax.native-rust-sdk.v1`. It binds the exact
source revision and current target, private Descriptor and Bundle digests,
every non-manifest file length and raw SHA-256, ordered export/import signatures,
stable public method mappings, selected capabilities, limits, and nonclaims.
An independent byte cursor replays the complete outer grammar before staging
and again from held published bytes. Phase C relies on private B's already
independent exact replay of its own Descriptor/Manifest grammar; it
reauthenticates B's returned digest and all six inner payload rows rather than
claiming a second implementation of the private grammar.

Public method names are injective and order-independent: lowercase letters and
digits pass through after `spx_`; `_`, `.`, and `-` become `_underscore_`,
`_dot_`, and `_hyphen_`. The generated safe facade exposes
`NativeRustSdkImports`, `NativeRustSdk`, and closed admission/import/status/call
types. The public module forbids unsafe Rust; only the unchanged private sibling
FFI module contains reviewed unsafe code. The bridge remains opaque,
same-thread, non-reentrant, and `!Send`/`!Sync`, with the private depth, call,
panic, capability, and success-only result-publication rules unchanged.

The generated scalar package exports
`remaining_crossings(&sdk) -> u32`. This read-only function reads the
bridge's own counter. An independent SDK starts with 4,096 crossings.
Entering an export costs one. Each invoked import costs one more. A
contract failure, callback error or contained panic does not refund the
crossings already taken. A refused crossing cannot run its body. Earlier
callbacks within that same operation may have run. The count reserves
nothing and grants no capability.

An application can check a known upper bound before starting a multi-step
operation. For example, [calculator.apply](../examples/calculator-rust/functions/math.spx)
uses three crossings on success. With two left, the export and the first
callback can run before the second callback fails with `AdapterRejected`.
Avoid automatic retries. If control flow can vary, a positive count alone
does not guarantee completion. The query is a package function, so a user
export named `remaining_crossings` still has its ordinary method and
eligible `exports::` entry. The generated safe Rust file, outer facade
and their manifest digests change. The descriptor, C ABI and private
FFI bytes keep their existing contracts.

Standalone and non-indexed scalar Project SDKs also offer short export
methods that forward to the encoded methods. For example, stable ID
`calculator.callback.apply` admits `sdk.apply(19, 22)`. Only the final
dot-separated component of the stable ID supplies a name. It must be
unique across all selected exports and imports and be an ordinary ASCII
Rust identifier without raw escaping. Empty ID components, Rust keywords,
`_`, `union`, `macro_rules`, `raw`, `safe`, `auto`, `default`, `new`,
`bridge`, `drop` and the entire `spx_` prefix are excluded. There is no
suffixing or selection-order tie-break. Display renames have no effect.

If every import qualifies, `Callbacks` implements `NativeRustSdkImports`
with one public field per import. Each field takes a function or borrowing
`FnMut` with that import's parameter types and closed
`NativeRustSdkImportResult<T>` result. An import-free host is `Callbacks {}`.
The adapter adds no boxing, allocation or blanket implementation.
If any import is ambiguous or ineligible, use the
[qualified fields](#imports-that-share-a-name) or implement the existing trait.
Encoded methods remain available in all cases. Short methods and callback
fields add no descriptor rows or ABI symbols. The authenticated package
includes the changed facade bytes. Indexed packages keep their existing
generated hosts. See the [borrowing example](../examples/calculator-rust/README.md).

The same all-or-none naming rule admits a second host, `Functions`.
For `failure infallible`, its field accepts `FnMut(Args) -> T`. For
`failure status "domain"`, the field accepts
`FnMut(Args) -> Result<T, ImportError>`. Here `Args` denotes the declared
positional parameters. A status-bearing host also exposes `ImportError`
with just `code: NonZeroU32` and `retryable: bool`. The generated adapter
selects the Import class and the existing descriptor-bound bridge supplies
the domain. It forwards each call once. A caught panic still produces
`HostPanicked`, including for an infallible function. Neither host infers
capabilities. Use `Callbacks` or the full trait to report `HostFailure`
separately. The [mixed source example](../examples/calculator-rust/functions/math.spx)
and [Rust implementation](../examples/calculator-rust/functions/main.rs)
exercise both signatures.

When there is at least one import and all import names qualify, a non-indexed
SDK also generates `RustHost`. Each method takes `&mut self` and the selected
scalar arguments in order. The return type and status mapping are identical
to those of `Functions`. An implementation supplies every method. There are
no default callbacks. The renderer uses explicit trait dispatch even if the
host has an inherent method with the same name.

`bind_host(&mut host)` returns a `BoundHost<'_, H>` implementing
`NativeRustSdkImports` for `H: RustHost + ?Sized`. This includes a borrowed
`dyn RustHost`. The adapter holds an exclusive borrow without allocating or
copying the host. Pass it to `NativeRustSdk::new` with the exact capability
list. The adapter grants no capabilities and uses the existing checked call
and panic boundary. A failed call does not roll back host side effects.
Neither the descriptor nor the preview formats change.

For one or more eligible imports, `Functions::with_state` consumes the
function fields and borrows one caller-owned Rust value exclusively. The
resulting `StatefulFunctions` implements `NativeRustSdkImports` when every
field accepts an additional first argument `&mut S` for the same `S`. Each
call reborrows the receiver for that invocation. Rust checks the lifetime
and exclusivity statically. The wrapper stores its fields privately and
uses no heap allocation or dynamic borrow checks. A field named
`with_state` remains a field and the adapter remains an inherent method.

The remaining arguments, result channels, first-failure behavior, explicit
capability admission and ABI are unchanged. The SDK can be dropped to
return access to the caller's state, including effects that preceded a
failure. Preview v1 continues to show the ordinary `Functions` bounds.
Prepend the mutable receiver to each of those bounds for this adapter.

`Callbacks::with_state` provides the same exclusive borrow for the full
callback interface whenever the host fields are eligible and nonempty.
The returned `StatefulCallbacks` takes the preview's `Callbacks` bounds
with `&mut S` prepended to each argument list. Each method returns
`NativeRustSdkImportResult<T>` directly. A `HostFailure` stops the call even
for an infallible import. A status requires a declared failure domain and
the `Import` class. The bridge supplies the domain and rejects other
classes. A panic or failure skips later calls in the expression. Earlier
host mutations remain visible when the SDK releases the borrow.

### Imports that share a name

A non-indexed source or Project SDK with at least one import and no
complete set of short field names provides `QualifiedFunctions` and
`QualifiedCallbacks`. For **every** import, the field name is the exact
encoded method from `NativeRustSdkImports`. Use the manifest's import
`method` or the method in the checked preview declaration. For example,
`left.read` and `right.read` give `spx_left_dot_read` and
`spx_right_dot_read`. No winner is selected. Even an unrelated field
uses its full encoding. This also applies to an export/import collision
or an import whose tail is a Rust keyword.

The two types have the same closure bounds, status mapping and capability
checks as `Functions` and `Callbacks`, respectively. Calling `with_state`
produces `StatefulQualifiedFunctions` or `StatefulQualifiedCallbacks`
with the same exclusive borrow. The short adapters and `RustHost` remain
absent in this case. If all imports have usable short names, the SDK
keeps the existing short types and omits the qualified ones.

Preview v1's `host` field still describes only short names. It is
`null` for these imports. The [calculator example](../examples/calculator-rust/README.md#bind-two-imports-with-the-same-name)
uses both qualified adapters. The generated facade and its authenticated
digest change for these selections. The descriptor and FFI stay the same.

### Named callback arguments

Non-indexed scalar source and Project SDKs with imports expose a
`callback_args` module. Each import has an argument struct under its
encoded method name, such as `callback_args::spx_host_dot_double`.
Short aliases such as `callback_args::double` appear only when **all**
imports have usable short host names. For [qualified hosts](#imports-that-share-a-name),
use the encoded name for both the host field and the argument type.

The struct has one field per parameter, with the same
[escaping rules](#named-arguments) as exported argument records. Renaming
a parameter changes its Rust field name. A zero-argument callback receives
an empty struct. The [calculator example](../examples/calculator-rust/README.md#read-callback-arguments-by-name)
uses both adapters.

- `bind` passes the record to a closure. `bind_with_state` passes a
  mutable state reference first, then the record. Attach that state to
  the host with `.with_state(&mut state)`.
- Both adapters return the closure's result unchanged. The chosen host
  constrains its type, including `Result<T, ImportError>` for a fallible
  `Functions` field or `NativeRustSdkImportResult<T>` for a `Callbacks` field.

Binding adds no heap allocation or crossings. The same bridge enforces
capabilities, status conversion and panic handling. Trait methods and
the `--rust-host`, `--rust-callbacks` and `--rust-state` templates keep
positional arguments.

### Signed extrema and magnitude

Scalar exports admit the checked compiler identities `core.num.i64_min`,
`core.num.i64_max` and `core.num.i64_abs` with their
[language signatures](NUMERIC-FUNCTIONS-V1.md). Each adds zero crossings.
Both arguments of an extremum are evaluated once, left to right, before
the comparison. The magnitude operation checks the signed minimum before
negation. That failure uses `semaprax.arithmetic.v1` code 8 in the language
and the existing nonretryable negation status in the Rust bridge
(`semaprax.native-rust-semantics.v1`, class `Semantic`, code 1).
No result is published after failure. Replay independently reconstructs
the comparison, guard and status from resolved identities.

The [inline method syntax](../crates/semaprax-inline/README.md#bound-a-signed-value)
generates the same calls. Nullary functions sharing an extrema name
remain ordinary declarations.

### Scalar bitwise expressions

Scalar exports support the [seven signed word operations](NUMERIC-FUNCTIONS-V1.md#bit-operators).
The SDK recognizes the reserved compiler identities after type checking.
Complement takes one argument. Binary operands run once from left to
right. Each operation adds zero host crossings. Calls in its operands
retain their costs, permissions and failure order.

Shift counts must be between 0 and 63 inclusive. The bridge checks the
count after evaluating both operands and returns a nonretryable
`Semantic` error with code 7 for an invalid count. This represents the
language's `semaprax.convert.v1` code 1 in the native Rust status domain.
No result is published on failure. The generated C shifts unsigned words,
implements sign fill explicitly for `>>` and copies the resulting bits
into an `int64_t`. Artifact replay reconstructs the guards and operations
from the HIR identities.

The [inline example](../examples/calculator-rust/inline-functions/shift.rs)
replaces any of eight bytes and specifies which bits must stay unchanged.
Use [inline proof verification](../scripts/graph_review/VERIFY-CONTRACTS.md#prove-semaprax-inside-a-rust-file)
to check the embedded functions. Run `bash scripts/opt3526.sh --shift-only`
for both that caller and the [failure cases](../examples/calculator-rust/inline-functions/shift-errors.rs).

### Computed match selectors in inline Rust

The [inline helper](../crates/semaprax-inline/README.md#match-a-computed-value)
lowers a computed scalar selector to one immutable binding immediately
before its conditional chain. It evaluates at the selected branch only.
Each pattern reads the same result. A selector error precedes every guard
and arm. The expression contributes its ordinary checked callback costs
and effects once. The declaration matcher binds the authored selector.
Generated temporary names have no Rust source location and no public
ABI identity.

The helper accepts [signed integer ranges](../crates/semaprax-inline/README.md#match-a-range).
Each interval contributes one case. The lower bound is inclusive.
The upper comparison is `<` for `..` and `<=` for `..=`. A one-sided
pattern (`..b`, `..=b`, `a..`) emits only the written comparison.
The helper uses the missing signed extreme for overlap checking alone.
Bare `..` is invalid. No comparison adjusts the endpoint at run time.
A group joins the individual pattern tests with
lazy disjunction before evaluating its guard. The helper rejects empty
intervals and overlaps with alternatives in the same arm or an earlier
unguarded arm.

A [parenthesized match](../crates/semaprax-inline/README.md#use-a-match-in-an-expression)
on a named scalar also works inside an expression. The helper expands it
in place to a grouped conditional with expression arms. Evaluation of a
preceding operand can fail or skip the match before any guard runs.
Block arms and computed selectors require the existing tail or local
binding form. The original patterns remain in the Rust matcher. Generated
control tokens and duplicate selector reads have no Rust source location.

The inline [`matches!` expression](../crates/semaprax-inline/README.md#test-membership-in-a-pattern)
accepts a named scalar and one group of up to 32 disjoint alternatives.
It lowers to parenthesized comparisons and a single lazy guard.
An optional trailing comma is accepted. A computed selector, scalar
wildcard, binding or arbitrary macro is rejected. No Rust macro resolution takes
place. The matcher retains the authored tokens. Diagnostics can map
the first selector read, endpoints and guard to their original spans.
Repeated reads and generated operators have no independent Rust span.

[Tuple membership](../crates/semaprax-inline/README.md#test-several-values-together)
accepts two to eight distinct named scalars with matching pattern arity.
A field is a nonempty group of disjoint alternatives of one type or a
wildcard. Each position must be constrained somewhere and have consistent
types. Two rows overlap if their fields intersect in every position.
Reject overlapping rows and count each literal, range or wildcard toward
the shared limit of 32. The helper combines fields with lazy conjunction,
rows with lazy disjunction and applies one optional guard to the group.
There is no tuple value in the SDK or change to the wire types.

A [whole predicate](../crates/semaprax-inline/README.md#match-cases-in-a-contract)
in `requires` or `ensures` can match a named scalar. The helper uses
the same pattern tests and lazy guards. A computed selector or a braced
arm is rejected before SDK generation. Expression arms must satisfy
the usual Boolean and purity checks for contracts. The expansion
introduces no locals and grants no callback authority.

An [immutable local](../crates/semaprax-inline/README.md#reuse-a-match-result)
can take a complete match as its initializer. The selector binding, if
needed, precedes the user binding in the same block. It follows all
earlier statements. The user binding receives the selected arm's value
once, after any guard and arm effects. Failure prevents the binding and
all subsequent statements. The existing checked SDK handles the lowered
conditionals and locals. The native ABI and grants are unchanged.

### File-backed Rust declarations

The [Cargo helper](../crates/semaprax-inline/README.md#share-a-semaprax-file)
accepts `source file;` when the trusted caller supplies one explicit module.
The marker grants no file access. The helper uses the same standalone
scalar SDK stdin route, requested exports, imports and capabilities as
the literal form. The generated matcher checks the module bytes in
addition to the Rust declaration. The native ABI remains unchanged.

For a single shared pure entry point, file-backed source preview accepts
`--expect-export ID`. It checks the Rust selection before SDK admission
and withholds source if the declaration contains any other export, import
or capability. The [combined check](../examples/mobile-bindings/README.md#include-a-rust-host-in-the-export-check)
uses this condition to compare the Rust selection to the mobile and Web
export. It makes no claim about Rust execution.

### Call errors and free exports

The generated admission and call errors, and `ImportError` when present,
implement `Display` and `std::error::Error`. A Rust caller can use `?`
with a boxed standard error and downcast it to recover the exact failure.
Match on the typed value to make retry decisions. Display text omits
arguments and panic payloads. A caught panic does not roll back effects
already performed by a host function.

A non-indexed scalar SDK with no selected imports and no capabilities
also emits an `exports` module if at least one direct export name is
eligible. Each such name is a free function with the same arguments and
result payload as the direct method. This applies to single-source and
Project packages. An ambiguous or ineligible name keeps its encoded
method only. The preview formats still describe the underlying methods.

Each invocation constructs a fresh `NativeRustSdk::new(Functions {}, &[])`
and calls the encoded method. No host state is shared and no capabilities
are inferred. Reuse an explicit SDK to avoid repeated admission in a hot
loop. The free function returns `Result<T, exports::Error>`.
`Error::Admission(NativeRustSdkAdmissionError)` and
`Error::Call(NativeRustSdkCallError)` retain the original errors, including
the complete semantic status. Display delegates to the inner error and
`std::error::Error::source` returns it. This convenience API changes no
native ABI or failure mapping.

Each eligible direct export also offers a synchronous `<name>_callback()`
method unless the resulting name matches any selected ID tail or starts
with `spx_`. The direct method takes precedence. For example,
`sdk.apply_callback()` returns
`impl FnMut(i64, i64) -> Result<i64, NativeRustSdkCallError> + '_`.
Zero-argument exports produce `FnMut()`. The closure borrows the SDK
exclusively and forwards arguments to the direct method on every call.
It keeps the same explicit error and panic handling. The SDK cannot be
used separately during that borrow or sent through it to another thread.
This adapter neither registers a callback nor stores a SEMAPRAX environment.

`SEMAPRAX_ARCHIVER` must select one explicit absolute held image. Linux uses
the frozen deterministic `rcsD` invocation; macOS admits only
`/usr/bin/libtool -static -D`; x86-64 Windows admits only the exact
`Hostx64\\x64\\lib.exe` below `SEMAPRAX_VCTOOLS` with `/NOLOGO /BREPRO`.
The archive is built in a private held nonce stage, admits one exact
byte-identical object member plus the closed platform metadata-member grammar,
and is copied create-new into the outer inventory only after settlement. The
bounded linker-index payloads are archive-digest-bound and exercised by the
real external link, but their platform-specific symbol-table semantics are not
independently reconstructed in Phase C.
AArch64 Windows remains rejected because no matching ARM64 Visual C++ tool plan
is frozen.

Darwin's archive call returns a closed failure phase and explicit settlement
state. Failures before any namespace mutation are `Settled`; a scratch
`mkdirat` followed by failed reopen and every failure after process entry are
`Uncertain`. That state is absorbing through the safe facade and builder: no
speculative pathname deletion, scratch or owned-stage discard, outer-stage
creation, later tool action, or publication follows. The inert inner/archive
stages remain for caller reconciliation. Linux and Windows legacy sys errors do
not yet carry affirmative settlement evidence, so their safe-facade failures
are conservatively uncertain as well. This proves fail-stop handling locally,
not that the real hosted macOS successful path has been accepted.

Every nested Windows Cargo command used by the generated-package evidence
validates the absolute `SEMAPRAX_VCTOOLS`/`SEMAPRAX_LINKER` lexical relation,
requires the final linker pathname to be a regular non-symlink file, binds it
through Cargo's x64 MSVC target linker variable, and removes ambient `LINK` and
`_LINK_` option channels. It deliberately leaves `LIB` and `INCLUDE` intact and
does not rewrite `PATH` or `RUSTFLAGS`. This is pathname configuration, not a
held-linker or ancestor-authority claim, and it does not close a same-path
substitution race. The Windows C compiler plan also fixes
`-mno-incremental-linker-compatible` so the COFF object `TimeDateStamp` is zero
before archiving. `lib.exe /BREPRO` remains required for archive metadata but
cannot normalize an already nondeterministic member. The real Windows archive
gate therefore compiles the production object twice, requires exact byte
equality, and only then performs exact archive-member admission.

The outer package has an explicit one-way publication transition. Phase C
performs its final exact root/src/native inventory replay while cleanup
authority is still complete, settles every held regular file, closes both
descendant directory handles, and retains only the parent plus authenticated
root-stage authority for the no-clobber rename. This is required on Windows,
where renaming a directory that still contains held open descendants is
correctly denied. Once settlement starts, any failure leaves the exact inert
stage for caller reconciliation; cleanup is never attempted with incomplete
descendant authority. Success still reopens and independently authenticates
the published nine-file package.

Phase C caps source, Spec, Descriptor, inner manifest, generated Rust, outer
manifest, object, and archive carriers; the archive cap is 8,388,608 bytes and
the outer-manifest cap is 1,048,576 bytes. It does not extend private A+B's
33,554,432-byte pre-reserved cumulative-builder proof: Phase-C cumulative
high-water, allocation-failure recovery, and OOM recovery remain explicit
nonclaims. The external calculator and callback consumers depend only on the
generated package, compile locked and offline, and exercise stable-ID exports,
the Rust-import callback, status mapping, deterministic double builds, display
rename preservation, and one same-source Rust/native-C/Core-Wasm result.
The exact-head three-host promotion gate is satisfied at the commit and run
cited above.

### Project Native Rust SDK v1

The additive `build_project_native_rust_sdk(manifest_path, output)` entry point
builds the same exact nine-file generated package from one authenticated
Project Manifest v1 snapshot. The Project root retains the manifest and every
declared source handle while lending a non-constructible subject to the
builder. The subject binds the canonical manifest bytes and digest, Project
and workspace revisions, complete Project-graph digest, sorted exact source
path/schema/revision/digest/length facts, entry module, and the manifest's
sorted stable-ID Web exports with their exact module/path origins. The builder
consumes the already linked and validated entry `ResolvedProgram` directly; it
does not flatten, reparse, or reconstruct cross-file meaning.

The target-neutral subject schema is
`semaprax.project-native-rust-subject.v1`. Target-specific ABI facts remain in
the distinct `semaprax.project-native-rust-interop-descriptor.v1` descriptor,
`semaprax.project-native-rust-interop-bundle.v1` private bundle, and
`semaprax.project-native-rust-sdk.v1` outer manifest. Their domain-separated
digests and exact replay prevent a direct-source subject, Project subject,
descriptor, bundle, or outer manifest from being substituted for another.

That subject records exactly one pair: Project schema `semaprax.project.v1` and
graph schema `semaprax.project-semantic-graph.v1`. A Project with any other
pair, which includes every indexed Rust build (graph v5 or v7), gets
`semaprax.project-native-rust-subject.v2`: the same members with the real two
schemas, under the digest domain
`semaprax.project-native-rust-interop.subject.v2`. A reader of v1 accepts only
the v1 pair. A reader of v2 accepts Project schemas v1 to v34 and Project
graphs v1 to v8, refuses the v1 pair, and names a schema it does not know.
Both readers check the Project schema against the embedded manifest. For a
table manifest the profile determines the Project schema. The
descriptor and bundle versions stay as they are, since both bind the subject by
its digest. Until 2026-12-25 every subject named the v1 pair; such a bundle of
another Project is not rewritten, and building it again gives new digests.

The returned `ProjectNativeRustSdkBundle` exposes the authenticated Project
revision, workspace revision, and Project-subject digest in addition to the
ordinary SDK bundle.

The same unpublished builder crate exposes the strict workspace binary
`semaprax-native-rust-sdk`. Its `project` route has grammar `project --manifest-path
<path> --output <fresh-absolute-path>` with each option exactly once. It
rejects missing, repeated, unknown, and trailing arguments and relative output
before delegating exactly once to `build_project_native_rust_sdk`. Success is
one compact JSON object plus LF with schema
`semaprax.project-native-rust-sdk-result.v1` and exact ordered keys
`crate_name`, `manifest_digest`, `project_revision`, `schema`,
`subject_digest`, `target_triple`, and `workspace_revision`. Failure output is
path-, source-, and tool-output-free. A Project with a profile is refused with
`SPX-J114`, which names the profile and points to `semaprax build --target
rust`. The builder remains the sole owner of fresh-child admission, held-path
authentication, tool execution, and publication.

#### Standalone owned data from stdin

Use the [owned-byte consumer](../examples/owned-data-rust/README.md) to
preview the Rust methods and build their SDK from the same source.

```text
semaprax-native-rust-sdk preview-owned --stdin --export <id> ... [--diagnostic-json]
semaprax-native-rust-sdk owned --stdin --export <id> ... [--diagnostic-json] --output <fresh-absolute-path>
```

Supply 1–32 unique export IDs in sorted order, one `--export` per ID.
Both commands accept up to 16 MiB of UTF-8 on stdin. The optional
`--diagnostic-json` requests redacted diagnostics on stderr. Both JSON
reports include `source_digest`, the `sha256:` digest of the exact input
bytes, and `descriptor_digest` for the checked interface.

- `preview-owned` accepts no output path. Its schema is
  `semaprax.standalone-owned-rust-sdk-preview.v1`. Each entry in
  `exports` contains `id` and `signature`. The latter is the exact generated
  method declaration up to the first opening brace, of the form
  `pub fn …(&mut self,…)->Result<…,CallError>`.
- `owned` publishes to a fresh absolute path. Its receipt uses schema
  `semaprax.standalone-owned-rust-sdk-result.v1` and adds `crate_name`,
  `manifest_digest` and `target_triple` to the two digests.

This is standalone v8 evidence only. The Project, workspace and graph
slots carry synthetic values bound to stdin with separate digest domains.
Each is the lowercase `sha256:` digest of the ASCII domain
`semaprax.standalone-owned-rust-sdk.v1`, NUL, the slot name (`project`,
`workspace` or `graph`), NUL and the full ASCII `source_digest` including
its prefix. They confer no Project authority. Preview replays the
descriptor without checking native tools or emitting a provider. The
build checks provider generation, target and publication separately.
Invalid flags, duplicate IDs and unordered selections return `SPX-B112`
and exit 2 before reading stdin. The scalar callback and capability
options are unavailable on both routes.

The source builder uses the descriptor-bound v8 provider for `i64`,
`bool`, `usize`, `Bytes`, `Option<Bytes>` and `Result<Bytes, i64>`
results together. It still publishes standalone evidence. The older
`build_native_rust_owned_data_sdk` compatibility entry point keeps its
owned-byte result restriction. For the input mapping and nested error
types see [Public Owned Data API v1](PUBLIC-OWNED-DATA-API-V1.md).

#### Standalone UTF-8 results from stdin

Select the matching pair of commands when a method needs to return a
Rust `String`. Use the same input limit, sorted export list and fresh
destination rules as [standalone owned data](#standalone-owned-data-from-stdin).

```text
semaprax-native-rust-sdk preview-owned-utf8 --stdin --export <id> ... [--diagnostic-json]
semaprax-native-rust-sdk owned-utf8 --stdin --export <id> ... [--diagnostic-json] --output <fresh-absolute-path>
```

The [v10 closure rules](PUBLIC-OWNED-UTF8-API-V1.md) admit a literal
or a direct call to a retained function for a `string` result. A String
intrinsic such as `string_from_str` gives `SPX-J113`. Each result preserves
its exact UTF-8 length, including embedded NUL. The same selection can
return binary values as `Vec<u8>` and accept borrowed text or bytes.
The combined borrowed input and individual owned result limits are
65,536 bytes each. A byte vector never passes through a text decoder.

Preview and build use `semaprax.standalone-owned-utf8-rust-sdk-preview.v1`
and `semaprax.standalone-owned-utf8-rust-sdk-result.v1` with the same fields
as the v8 reports. Synthetic subject slots use the separate domain
`semaprax.standalone-owned-utf8-rust-sdk.v1` and the slot encoding above.
The provider binds the exact v10 descriptor. The lower package checks
that binding and verifies `no_project_v10_activation` in
`semaprax.native-rust-owned-utf8-sdk.json`. These commands confer no
Project authority and require no workspace manifest.

With the native tools configured and a private absolute `TMPDIR`, run
`python3 scripts/opt3585.py /absolute/path/to/semaprax-native-rust-sdk`
to compare the preview with the package and run the offline Rust caller.

#### Propagate owned SDK errors in Rust

The descriptor-bound v8 owned-data and v10 UTF-8 SDKs implement
`Display` and `std::error::Error` for `CallError`. The legacy unbound v8
compatibility entry point keeps its original generated bytes.
A Rust function returning
`Result<T, Box<dyn std::error::Error + Send + Sync>>` can use `?` on
construction and calls. The boxed error retains the concrete type for
downcasting to `CallError`. The SDK and inline session remain thread-bound.

For a SEMAPRAX `Result<Bytes, i64>`, choose `T = Result<Vec<u8>, i64>`.
One `?` propagates only the outer SDK failure. A domain error remains
an ordinary return value, as shown in the [inline caller](../crates/semaprax-inline/README.md#return-optional-bytes-or-a-domain-error).

#### Standalone scalar SDK from stdin

For one standalone source, use
`semaprax-native-rust-sdk source --stdin --export <id> [--import <id>] [--capability <id>] [--diagnostic-json] --output <fresh-absolute-path>`.
The options may appear in any order. Supply `--stdin` and `--output` once
each. Repeat the selection options once per ID, with 1–32 exports, 0–32
imports and 0–64 capabilities. Each value is one argument of 1–128 ASCII
bytes drawn from lowercase letters, digits, underscore, dot and hyphen.
A leading hyphen is reserved for options. IDs must be unique within each
list, and exports and imports must be disjoint. The builder checks the
selected closure and exact capability set derived from the selected imports.

The command reads up to 16,777,216 bytes of nonempty UTF-8 from stdin,
probing at most one more byte for overflow. It passes the input to
`build_native_rust_sdk` with the fixed diagnostic name `stdin.spx`.
There is no source file lookup, Project discovery or implicit capability.
The same held-tool checks, target limits, digest rules, fresh publication
and callback ABI apply. This route does not authorize Wasm imports.
A successful command emits one compact JSON object followed by LF with
ordered keys `crate_name`, `manifest_digest`, `schema`, `target_triple`
and schema `semaprax.native-rust-sdk-result.v1`. Invalid arguments exit 2
with `SPX-B112`. Input or builder refusal exits 1 with a code and fixed
message on stderr, without source, paths or tool output. An output-stream
failure after publication reports `SPX-I233` and cannot undo the build.
See the [callback consumer](../examples/calculator-rust/README.md).

To inspect that same single-source selection, use
`semaprax-native-rust-sdk preview --stdin --export <id> [--import <id>] [--capability <id>] [--diagnostic-json] [--json | --rust-host | --rust-callbacks | --rust-state | --rust-named | --call-plan | --rust-api]`.
This command shares the source selection, UTF-8 input bounds, diagnostic
label and redacted error rules above. It accepts neither an output path
nor a manifest. It prepares the selected preview once without starting
native tools or staging files. The default report shows the current host
target, module, required capabilities and Rust signatures by stable ID.

For either stdin command, supply `--diagnostic-json` once to receive a
redacted diagnostic on stderr for rejected input or a builder refusal.
Success output and the choice of preview report are unchanged. The record
is one compact JSON object plus LF with ordered keys `code` (the first
diagnostic code), `schema` (`semaprax.native-rust-sdk-diagnostic.v1`) and
`span`. The span is `null` without a usable stdin location. Otherwise its
ordered keys `end` and `start` give the exclusive end and inclusive start
as zero-based UTF-8 byte offsets in the original input. No source excerpt,
filename or tool output is included. Option and stream errors remain text.

Supply `--json` once for one compact UTF-8 object plus LF. The schema is
`semaprax.native-rust-sdk-preview.v1`. Its keys in order are
`capabilities`, `descriptor_digest`, `exports`, `imports`, `module`, `schema`,
`source_revision` and `target_triple`. Both digests use the SDK's
`sha256:` spelling. The source revision binds canonical source. Export rows
contain `callback`, `direct`, `encoded` and `id`. Import rows contain
`encoded`, `failure_domain`, `host` and `id`. The host object contains the
`callbacks` and `functions` closure bounds and the field `name`.
Unavailable optional signatures, domains and host objects are JSON
`null`. Lists follow canonical selection order. A successful preview
cannot be used to authorize a later build.

Supply `--rust-host` once to print an editable Rust module plus LF. The
module defines `pub struct Host;` and implements `NativeRustSdkImports` from
`semaprax_generated_native_rust_sdk`. It uses the checked encoded method
signatures in canonical order, including when short names collide. Each stub
ignores its arguments and returns `NativeRustSdkImportResult::HostFailure`.
An empty import selection generates an empty trait implementation. No
source body, capability grant or host execution is included. The caller
must separately build the SDK for the same selection and explicitly admit
capabilities.

Supply `--rust-callbacks` to generate an editable module with
`pub fn callbacks() -> impl NativeRustSdkImports`. The factory returns
`Callbacks` with one typed closure per selected import, in canonical
order. It uses the SDK's checked Rust field names and scalar argument
and result types. Closure parameters are positional (`arg_0`, `arg_1`, …).
Every unedited body returns `NativeRustSdkImportResult::HostFailure`,
including for an import with no declared status domain. The factory
grants no capabilities. Pass its result to `NativeRustSdk::new` with
the exact grants for the selection.

The factory requires at least one import and a complete set of usable
names. A missing, reserved or ambiguous field name, or an empty selection,
produces `SPX-B112` with exit 1 and empty stdout. Use `--rust-host` in
those cases. Both preview commands apply the usual source or Project
checks before rendering a template.

Supply `--rust-state` to print an editable module whose callbacks borrow
a single mutable Rust value. It defines an empty `State` with `Default`
and a factory with this signature.

```rust
pub fn callbacks(state: &mut State) -> impl NativeRustSdkImports + '_
```

The generated factory uses `Callbacks` when every field has a usable
short name and [`QualifiedCallbacks`](#imports-that-share-a-name) otherwise.
Every closure takes `state: &mut State` before its checked positional
arguments, even when there are no other arguments. Each body initially
returns `NativeRustSdkImportResult::HostFailure`. The factory calls
`.with_state(state)`. The SDK holds an exclusive borrow, and effects
remain visible to the caller once the borrow ends. An empty import
selection gives `SPX-B112` with exit 1 and empty stdout. See the
[editable example](../examples/calculator-rust/README.md#generate-callbacks-that-share-state).

Supply `--rust-named` to print an editable module with
`pub fn callbacks() -> impl NativeRustSdkImports`. It uses
[`callback_args`](#named-callback-arguments) to read each checked field
with its Rust type. The factory uses `Callbacks` when every short name is
available and `QualifiedCallbacks` with encoded names otherwise. An import
without parameters gets `let _ = args;`. Every unedited callback returns
`NativeRustSdkImportResult::HostFailure`. Selecting no imports gives
`SPX-B112` with exit 1 and empty stdout.

Both preview commands append one LF. The Rust functions
`preview_native_rust_sdk_named_callbacks` and
`preview_project_native_rust_sdk_named_callbacks` take the same arguments
as their [call plan counterparts](#preview-argument-names-and-crossing-bounds)
and return `Result<String, Vec<Diagnostic>>` without the LF. See the
[calculator edits](../examples/calculator-rust/README.md#generate-callbacks-with-named-inputs).

Choose at most one of `--json`, `--rust-host`, `--rust-callbacks`, `--rust-state`,
`--rust-named`, [`--rust-api`](#preview-the-generated-rust-api) and
[`--call-plan`](#preview-argument-names-and-crossing-bounds). Repeating
or combining modes, or passing one to a build, is a usage error (`SPX-B112`, exit 2).

An explicitly selected Rust API index uses `indexed-project --manifest-path
<path> --selections <json-file> --output <fresh-absolute-path>`. The selection
file has schema `semaprax.indexed-project-selection.v1` and a nonempty
`selections` array of at most 32 objects with exactly `source_path`,
`import_id`, `index_path`, and `package_source_path` string fields. Source
paths are Project-root-relative and contain only normal path components;
index and package source paths are absolute. The file and each source are
bounded before parsing. The command replays each prepared index, derives its
exact package identity, and delegates to the same indexed Project builder
used by the library API. It emits one bounded result object with schema
`semaprax.indexed-project-native-rust-sdk-result.v1`; a stale source or
package/index mismatch fails before publication. Preparing the index is an
explicit separate step, never triggered by this build command or by an
editor/context query. A CLI-only workflow is: prepare and save the index
with a pinned extractor, write the selection file, run `indexed-project`,
then build and test the generated Cargo package from its fresh output path.
The preparation handoff is explicit: the Python extractor emits a
`semaprax.rustdoc-extractor.v2` envelope, and `indexed-prepare` admits it and
writes canonical `semaprax.rust-api-index.v2` bytes. For example, from a
locked package and an already captured nightly rustdoc JSON file:

```sh
python3 crates/semaprax-rust-api-index/tools/rustdoc_json_to_index.py \
  --rustdoc-json "$RUSTDOC_JSON" --package-name regex --package-version 1.13.1 \
  --source-sha256 "$SOURCE_SHA256" --renamed-from regex_alias \
  --target "$TARGET" --feature-digest "$FEATURE_DIGEST" \
  --stable-rustc-version "$STABLE_RUSTC_VERSION" \
  --source-root "$PACKAGE_SOURCE_ROOT" --rustdoc-version "$PINNED_RUSTDOC_VERSION" \
  --rustdoc-format-version "$RUSTDOC_FORMAT_VERSION" \
  --select regex::Regex::is_match --output "$EXTRACTOR_ENVELOPE"
semaprax-native-rust-sdk indexed-prepare \
  --extractor-output "$EXTRACTOR_ENVELOPE" --output "$PREPARED_INDEX"
semaprax context "$SAVED_SPX" rust.host.method \
  --rust-index "$PREPARED_INDEX" --max-bytes 4096
semaprax-native-rust-sdk indexed-project \
  --manifest-path "$PROJECT_MANIFEST" --selections "$SELECTIONS_JSON" \
  --output "$FRESH_SDK_DIRECTORY"
cargo test --offline --locked --manifest-path "$FRESH_SDK_DIRECTORY/Cargo.toml"
```

`$SELECTIONS_JSON` uses the schema and four exact fields described above;
its `index_path` is `$PREPARED_INDEX`, and `package_source_path` points to
the exact selected Rust crate source. Every path passed to `indexed-prepare`
is absolute and its output must be fresh. The extractor invocation is an
explicit operator action; context and editor queries never run it. If the
generated wrapper fails stable rustc compilation, capture rustc JSON and use
`indexed-diagnostics` below to inspect the source-located requirement.

For a failed generated-wrapper build, capture rustc JSON diagnostics and run
`semaprax-native-rust-sdk indexed-diagnostics --manifest-path <absolute-path>
--selections <absolute-json-path> --rustc-json <absolute-jsonl-path>
--generated-file <absolute-wrapper-path>`. The command accepts one selected
import and maps only errors whose primary span names that exact generated
wrapper. It replays the selected index and checks the saved `.spx` declaration,
then emits `semaprax.indexed-rustc-diagnostics.v1` with its source span, index
identity, mapped diagnostic, and original rustc detail. Captured output is
labelled `external_unverified`: this read-only route does not attest who ran
rustc, invoke tools, build a package, or publish an artifact. Empty,
oversized, foreign-file, and ambiguous captures fail with `SPX-B149`.

The prepared-index inspection route is `semaprax context <saved-file.spx>
<import-stable-id> --rust-index <index.json> --max-bytes 4096`. To inspect
candidate public paths before writing an import, use `semaprax context
<saved-file.spx> <path-prefix> --rust-index <index.json> --candidates
--max-bytes 4096`. Both routes replay the supplied bytes and return bounded
metadata without running Cargo, rustc, rustdoc, or a build script. They report
unsupported signatures and setup status; a truncated response is explicitly
marked. For index preparation, an operator first runs the pinned rustdoc JSON
extractor against the locked Cargo package outside the query route, then runs
`python3 crates/semaprax-rust-api-index/tools/rustdoc_json_to_index.py --help`
to see the required package name/version, exact source digest, target, feature
digest, stable rustc version, source root, rustdoc version/format, selected
item paths, and output arguments. Save that output as `index.json`; the
`indexed-project` selection file points to its absolute path and the exact
package source file. A replay/identity diagnostic means those recorded facts
must be refreshed; the CLI does not silently rebuild the index.
The targeted selected-import context is an additive read-only view. Generic
agent context, semantic impact, and review still refuse native Rust imports
with `SPX-G218` (or the source-located missing-index `SPX-B147` for an
unprepared selected import); they never silently omit an import node.

### Manual Rust adapter for a rejected indexed API

`context --rust-index` and `context --candidates --rust-index` keep a rejected
item's `support: "rejected"` and precise `reason`. They also show the single
`manual_adapter.action: "explicit_scalar_callback"` escape hatch. Where the
application can express the required data through the bounded scalar bridge,
declare an explicit `import rust fn` with a persistent `@id`, typed parameters,
selected `effects`, and `failure status "domain"` (or `failure infallible`).
Run `semaprax-native-rust-sdk project --manifest-path <absolute-manifest>
--output <fresh-absolute-path>`, then implement the generated
`NativeRustSdkImports` trait in the Rust consumer. That host implementation may
call the unsupported Rust API and deliberately convert its inputs and result
to the declared scalar contract. The manual callback retains the ordinary
effect and failure checks. It does not admit the rejected indexed signature,
infer ownership or lifetimes, or make arbitrary Rust types directly callable.

Focused local evidence builds and runs the six-export calculator Project as
both Web/Node and generated Rust consumers, applies the opt-in daemon display
rename, shuts the daemon down, then independently rebuilds and reruns both
consumers. It proves stable-ID behavior while requiring the Project,
workspace, subject, and changed-source revisions to change; it deliberately
does not claim whole-package byte equality across a semantic source rename.
Hosted Ubuntu/macOS/Windows promotion is satisfied by the blocking Project
Product Acceptance jobs in the exact run cited above. The unpublished
`semaprax-full build --target rust` route now admits this scalar Project SDK;
the standalone crates.io CLI remains unchanged. Exact Project-declared Cargo
inputs are a consumer handoff, not registry acquisition or a general ABI,
aggregate, resource, or support-promotion claim. The Project route also carries
an import selection, described next.

The Project route is no longer export-only. The subject's `imports` are the
sorted native Rust imports declared by the authenticated entry program, and its
`capabilities` are the sorted union of those imports' declared effects. Both
render as `[]` when there are none, so an import-free Project's subject bytes
are unchanged. Phase A independently re-derives the reached import set and
still rejects any disagreement. The `capabilities` row names the effects the
selected imports declare; it grants no host capability and is not a deployment
or authority fact.

Project v1 admission routes a linked entry program that declares a callback
away from the WebAssembly scalar-export emitter and admits it under `SPX-J117`
without deriving any target bytes or scalar WIT descriptor. Such a Project has
no Web target: Wasm still rejects native Rust imports with `SPX-W114`, the
ordinary native backend cannot lower a callback call site, and the public
scalar WIT accessor fails closed with the existing `SPX-J105`. Its only
consumer is the generated C and safe Rust bridge rendered from linked HIR.
`semaprax-native-rust-sdk project --manifest-path <path> --output <path>` on
such a Project publishes a generated package whose facade carries both the
selected SEMAPRAX export and the Rust callback trait method, and a locally
built Rust consumer completed the round trip Rust caller → SEMAPRAX export →
Rust callback → scalar result, including a declared-status failure surfacing
with its exact domain.

The original bidirectional Project witness was local to one macOS
`aarch64-apple-darwin` machine. Its exact subject remains historical; the
current implemented release corpus is HOSTED GREEN within its selected host
profiles. The builder crate and generated packages remain unpublished. The
earlier export-only run IDs above retain their original tag and scope.


## Bounded indexed Url Project views (RI-06)

`prepare_indexed_url_project_package` returns inert C, Rust, header, descriptor,
binding-plan and Cargo bytes for one exact registry profile: Url 2.5.8 with its
committed lock, archive checksum, default/std feature digest, selected index,
compiler and target identities. It executes no tools and grants no publication
authority. The caller must separately authorize and perform compilation and
execution. No RI-11 CLI registration is claimed for this route.

The selected declarations are exactly `url_alias::Url::parse` and
`url_alias::Url::as_str`. The constructor lowers to `Result<Url, i64>`; the
view lowers to `str` borrowed from receiver parameter zero and that exact
resource identity. The captured `parse` signature remains unsupported by
ordinary scalar discovery. Independent source and HIR checks authenticate the
closed pair. Module Graph v61, Project semantic Graph v7 and Workspace Graph
v6 carry the explicit `borrowed_from` relation; earlier shapes retain their
previous schemas. The scalar ABI remains unchanged.

The generated native path evaluates a checked `fn() -> i64` body with one
constructor site, one view site, a borrowed Result match and bounded byte-length
inspection. Canonical cleanup CFG order determines String and Url finalizers.
The view lease remains live through result computation and ends before owner
finalization; publication follows successful cleanup. Runtime carriers bind
context, owner slot/generation, lease generation, pointer and length. A live
view prevents owner drop and repeated view entry; stale or forged carriers
fail before target access. These guards supplement the checked source loan.

The owning selector
`public_sdk::indexed_tests::indexed_url_project::indexed_real_url_project_executes_receiver_tied_view_and_cleanup`
passed locally on `aarch64-apple-darwin`, Rust 1.98.0, real locked/offline Url
2.5.8 and Clang O0/O2. It proves authored result changes (41 to 42), parse-domain
failure (9), target pointer identity without adapter copies, one authored
String construction, zero live owners/views/Strings after cleanup, malformed
and stale carrier refusal, live-view/re-entry refusal before target counters,
and runtime failure after removing either the live-view or context guard.
Removing the generated finalizer is detected. Source view escape and a
temporary receiver fail with `SPX-T258` and `SPX-B107`; stale source and lock
bytes refuse preparation.

The generated Rust companion also exposes `with_exclusive_url`: a safe HRTB
callback primitive whose return type is independent of the exclusive loan.
It temporarily holds the Url outside the table, reserves its exact owner slot,
and restores it after success or a caught panic. Same-owner operations refuse
before target access; an independent owner in the same context remains usable.
No table `RefCell` borrow is held across user callback code. This primitive
does not admit arbitrary selected Semaprax `&mut` signatures.

The same owning harness now crosses a real C relay into a Rust callback while
an exclusive Url reference is live. It checks same-owner view/drop/nested
exclusive refusal, an unchanged target counter for those attempts, independent
receiver progress, mutation after callback return and restoration after panic.
Removing the per-slot exclusive check fails the unchanged consumer. Four
cross-crate rustc controls reject returned/stored/async exclusive-reference
escape and mutation while a derived view remains live. The source/HIR selector
`indexed_url_loan_source_negative_matrix` proves ordinary view use and refuses
move/drop/replacement during the view (`SPX-T265`), use after move (`SPX-O101`),
returned `str` escape (`SPX-O116`), a temporary receiver (`SPX-B107`) and a loan
across suspension/checkpoint (`SPX-T305`). These two owning tests passed locally
(2 passed, 0 failed/ignored, 206 filtered); the callback relay uses Clang O0.

The physical Url selector also runs a fixed-seed 1,024-case carrier mutation
corpus over context, generation, slot, lease, pointer and length. Each refusal
preserves the output sentinel, target-call count and genuine live lease.
Additional cases cover alignment, null output/input, host width/length bounds,
invalid UTF-8, stale views and reused slot generations. This is a bounded
hostile-input corpus, not an unbounded or coverage-guided fuzz campaign.

Generated C and its callback relay are compiled with Clang O1
`-fsanitize=address,undefined -fno-sanitize-recover=all`; the ordinary checked
body, callbacks and corpus complete, and a deliberate one-byte heap overflow
in the generated C String terminator is detected by ASan. Only the final Rust
consumer links the exact configured Clang sanitizer runtime, avoiding
instrumented proc-macro loading inside rustc. Rust dependencies are not
instrumented, and leak detection is disabled for this C boundary run. The
exact physical selector passed locally (1 passed, 0 failed/ignored, 207
filtered; 37.26s runtime). This is C ASan/UBSan evidence.

The separately selected `indexed_url_miri_carrier_and_exclusive_loan_corpus`
owning test builds the unmodified production Rust carrier and exclusive-lease
templates with real locked Url 2.5.8, without generated C or native FFI. It
runs the same fixed-seed corpus, dereferences the authenticated live backing
across carrier revalidation, refuses conflicting exclusive entry while a
shared slice remains live, and checks exclusive re-entry, mutation, restored
views and complete owner/lease cleanup. The local gate passed (1 passed, 0
failed/ignored, 208 filtered; 30.23s runtime) on `aarch64-apple-darwin` with
Miri `0.1.0 (c36f145719 2026-10-01)`, nightly `2026-10-02`,
`-Zmiri-strict-provenance -Zmiri-seed=1` and default leak checking. Toolchain
components and the pinned std lock dependencies were explicitly prefetched;
sysroot setup and the test itself run offline in private targets. Select
`SEMAPRAX_MIRI_CARGO` (absolute rustup Cargo path) and
`SEMAPRAX_MIRI_TOOLCHAIN`, then explicitly run this ignored owning test.
It does not interpret native C, callback FFI or the separately exercised
panic-payload quarantine path.

The exact Url binder also preserves precise `SPX-B145` refusal reasons for
higher-ranked, pinned, escaping, mutable, interior-mutable and raw-pointer
references, unmodeled lifetime relations and incorrect receiver modes. A
constructor with borrowed or self-referential result storage is refused because
this profile admits only the exact owned Url Result; no self-reference is
inferred from a nominal type name. Failed binding leaves the import unchanged.
The `indexed_url_loan_` owning filter passed locally (2 passed, 0 failed/ignored,
208 filtered; 0.02s runtime), including both the source loan matrix and nine
unsupported-shape controls. These reasons classify rejection only; they do not
relax exact indexed signature admission.

The bounded native M1 acceptance is covered by these separate gates:

| Acceptance | Owning executable evidence |
| --- | --- |
| Real owned receivers and eligible zero-copy input | `indexed_real_regex_project_generates_and_executes_locked_offline_owner_loan`; `indexed_real_url_project_executes_receiver_tied_view_and_cleanup`, with pointer/copy/allocation and authored-body controls |
| Owner-tied view and static lifetime errors | `indexed_url_loan_source_negative_matrix`, plus the Url Project cross-crate return/store/mutation/async compile-fail controls |
| Dynamic exclusive callback re-entry | Actual C/Rust relay, per-owner refusal-before-target counter, independent-owner success and lease restoration in the Url Project gate |
| Hostile inputs and memory safety | Removed-guard controls, deterministic carrier corpus, C ASan/UBSan success and detected-overflow control, and `indexed_url_miri_carrier_and_exclusive_loan_corpus` |
| Precise unsupported shapes | `indexed_url_loan_unsupported_shape_reasons` and the existing selected borrowed-signature source diagnostics |

This remains bounded local checked-body and generated Rust evidence. It does
not establish general mutable/exclusive returned-view source syntax, arbitrary
lifetimes, cross-thread use or a hosted profile. The Rust callback primitive
is not source callback syntax; other selected `&mut` signatures remain refused.
The full repository quality profile was not rerun for this completion; the
focused gates above are the claimed evidence.

## Diagnostics and nonclaims

The exact owned diagnostics are B106 noncanonical spec; B107 closed declaration
reason; B108 descriptor disagreement; B109 limit; B110 target/toolchain; B111
generated replay; B112 SDK admission; I230 Clang; I231 Rust link/run; I232
publication; I233 SDK publication; G218 Graph; and W114 Wasm. Diagnostics never
echo source, paths, tool output, secrets, panic payloads, or pointers.

The ordered nonclaims in every document deny resource/aggregate/pointer ABI,
cross-boundary allocation, Wasm detours, dynamic loading, public execution,
changes to callable/Graph/Agent/Economic/Workspace/Patch wires, sandboxing,
same-UID process signaling or task-port isolation,
cross-target reuse, unwind, abort/OOM/signal/process recovery, power-loss
durability, async/reentrant/cross-thread use, provenance or ambient authority,
error text/payload evidence, exactly-once effects, other ecosystem bindings,
dynamic dependency identity or filesystem-race isolation,
stable Rust ABI, public CLI/registry/network, general interop readiness, and
completion of a long-term completion-matrix row.

The focused CLI contract is exercised with:

```sh
cargo test --locked -p semaprax-native-rust-interop --test project_sdk_cli
```

The private A+B promotion gate is satisfied at the exact commit and run cited
above: Ubuntu, macOS, Windows, Rust 1.85, and the required Linux sanitizer lane
are green together, including Windows runtime/capacity settlement. This proves
only the frozen private scalar/static-link profile at that head. Phase C keeps
the three implementation crates and root package unpublished but adds the
narrow builder API and generated local package described above; its exact-head
three-host gate is satisfied by the run cited above. Local runs qualify only when
`RUSTC` and `CLANG` explicitly select the admitted absolute tools; an ambient
launcher or proxy is intentionally not equivalent evidence.
