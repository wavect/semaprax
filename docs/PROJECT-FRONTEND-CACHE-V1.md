# Project Frontend Cache v1

Audience: embedding-host authors, compiler contributors, and reviewers.

Status: implemented bounded profile; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md). Historical local,
authoring-time, ignored, or separately provisioned observations below retain
their narrower scope; public promotion and broader product completion remain
separately gated.

This opt-in cache belongs to one invocation. It skips lexer/parser and canonical
formatter calls for unchanged, unaffected modules by retaining compiler-created
source ASTs and cloning them for a fresh build. Every module
still undergoes semantic resolution, imported-stub validation, cross-file
identity/import/dependency checks, complete linking, graph construction, and
the ordinary manifest-selected Project profile admission. There is **no checked
HIR reuse**. This is incremental frontend reuse, not incremental semantic
verification or a persistent compiler cache.

This document continues to describe `new()` and the AST-only opt-in. The
separate [Semantic Cache v1](PROJECT-SEMANTIC-CACHE-V1.md) constructor adds
checked-module reuse and emits its own work schema; it does not change this
report's zero-HIR contract or make the source-backed store warm.

AST-only resolved-core reception keeps the full resolved owner and original
work counters, but does not materialize an owning synthetic key that this mode
would discard. Actual imported presentations acquire real spare declaration
backing uniformly before resolution; this raises ordinary/warm live storage
and is not a claimed savings. Semantic publication alone consumes it, as owned
by [Workspace Semantic Graph v1](WORKSPACE-SEMANTIC-GRAPH-V1.md).

Project finalization reuses the exact retained source AST for source Agent
extraction and prelude-bound source revision construction/replay. Each borrow checks the source bytes and path. It neither clones the AST nor
counts as a frontend cache hit. The revision hashing inputs and independent preflight fact checks
remain unchanged. A parser-call regression covers unchanged calculator builds
in both cache modes; this is local work-elimination evidence, not a measured
speedup or a claim that every Project profile performs zero parser calls.

An ordinary uncached Project build also uses a restored AST to select
the prelude while constructing each file revision (#3399). It reads the
same slot in the graph's current source directory and requires the original
metadata allocation, path and bytes. Detached or unmatched inputs use fresh
parsing. Native laws keep their separate grammar. Uncached validation still
recomputes each revision independently from the bytes. The
`ordinary_project_revision_` controls compare these passes on
`std-num-ratio-consumer`, including withheld dependency functions restored
before revision construction. The public parser counter excludes the initial
comment-preserving parse.

## Host API

```rust
ProjectFrontendSource::new(path: &str, source: &str)
    -> Result<ProjectFrontendSource, Vec<Diagnostic>>
ProjectFrontendCache::new() -> ProjectFrontendCache
cache.build(&ProjectManifest, &[ProjectFrontendSource])
    -> Result<ProjectFrontendBuild, Vec<Diagnostic>>
```

Source construction bounds and owns the supplied strings; it does not admit
their syntax, canonical form, path inventory, types, or effects. The manifest
owns the exact source path set. `build` performs full admission from caller-owned
bytes and returns an immutable `Arc<ProjectRevision>` through `revision()` or
`into_revision()`, plus a deterministic work report through `to_json()`.
No filesystem path is opened. There is no singleton, serialized-AST constructor,
cache root, source publication, interpreter call, or target execution.

```rust
ImageWorkspace::with_frontend_cache(Arc<ProjectSemanticImage>)
    -> Result<ImageWorkspace, Vec<Diagnostic>>
workspace.refresh_owned_sources(&ProjectManifest, &[ProjectFrontendSource], expected_old_image)
    -> Result<ImageRefreshReport, Vec<Diagnostic>>
```

Initial opt-in priming performs a full cold build and exact-compares its source,
manifest, Workspace, and graph facts with the retained image. Priming has a real
cost; a previously admitted image does not contain the cached source ASTs.
`refresh_owned_sources` then consumes proposed source bytes directly, without
requiring a preliminary cold build of the changed revision. After successful
admission it derives the next image, or reuses the old image `Arc` when every
revision fact is identical. Even that unchanged-source route runs the full
semantic/link/profile pipeline. Cache and image replacements commit only after
the complete bounded report is ready; rejection leaves both previous values
unchanged.

The existing `ImageWorkspace::new` and ordinary `refresh` route retain their
legacy output bytes and behavior. On an opted-in workspace, `refresh` can also
use cached parsing to independently rebuild a changed supplied revision, but
the caller may already have spent cold-build work obtaining that revision.
The owned-source API is the route that avoids that redundant preliminary work.

## Exact keys and narrow invalidation

One cache retains a single successful Project context. The context binds the
compiler package name/version, explicit compatibility identity
`semaprax.project-frontend-canonical-ast.v1`, and the entire canonical Project
manifest, including its profile and source inventory. Compatibility is not a
compiler-binary identity. A different context invalidates all entries.

Within a context, a hit requires an identical path and **exact canonical source
bytes**, including the source module identity and span-producing spelling. A
hash alone cannot admit a hit. Changed, newly present, and removed paths seed
invalidation; a newly introduced import necessarily belongs to a changed
source and cannot evade this rule. As of #130/#131, an *unaffected* module --
including a consumer whose only change is that a module it imports from
changed elsewhere -- is not additionally invalidated here: parsing and
canonicalizing one file is a pure function of that file's own bytes, so its
cached AST is bit-identical to a fresh reparse regardless of what any other
module did. All new imports, signatures, effects, named types, cycles,
identity collisions, and profile constraints are independently validated
afterward by the unchanged full pipeline against the sources actually present
in this build -- cached or freshly parsed alike -- so this invalidation set is
never semantic authority and narrowing it cannot let a provider's exported
change go unnoticed; it can only decide which unaffected files skip a
redundant reparse. The separate checked-module semantic cache (see
[Project Semantic Cache v1](PROJECT-SEMANTIC-CACHE-V1.md)) is unaffected by
this: its own exact per-module synthetic-AST equality check independently
embeds each import's current signature.

Cache entries become reusable only after the complete Project and its work
report succeed. A parser success followed by type, link, profile, graph, or
report failure does not install any entry. Private staging may share existing
immutable ASTs with the previous cache. There is no cache adoption from user
JSON, serialized HIR, an Image Store receipt, or disk artifacts.

## Actual work and bounds

The recursively key-sorted compact JSON report has one final LF, schema
`semaprax.project-frontend-cache-work.v1`, and a 65,536-byte maximum. It contains
compiler compatibility, `context_digest`, `project_revision`,
`manifest_context_reset`, sorted `invalidated_sources`, `work`, `retained`,
`limits`, and explicit nonclaims. The context digest is SHA-256 of
`semaprax.project-frontend-cache.context.v1\0`, the little-endian `u64` context
byte length, and the exact context bytes. It is descriptive, not admission
authority.

`work` records successful-build module parser calls, canonicalizer calls, cache
hits/AST clones, parsed/reused source bytes, and modules resolved. Parser and
formatter counters are incremented at the calls they describe; a cache hit
actually bypasses both calls. `checked_HIR_reused` is always zero and both full
cross-file checking and full linking/profile admission are marked mandatory.
These are operation counts, not elapsed-time benchmarks or proof of lower
overall memory usage. Canonical source bytes are still charged into the frozen
graph builder accounting on hits, preserving ordinary cold graph/Image bytes.

The cache retains at most 32 modules, at most 16 MiB of exact source bytes, and
at most 64 MiB of synthetic AST construction work, aligned with the ordinary
Workspace Semantic Graph builder. It does not treat that construction budget
as resident-memory or latency evidence.
Cache hits deep-clone the AST for the fresh build; ordinary parsed sources,
linked HIR, report values, and staged old/new generations can coexist under
their existing separate admission bounds. No aggregate process-heap bound or
constant-time refresh is claimed. Cache eviction is single-context replacement,
not an unbounded revision history or background GC.

Opted-in source refresh adds `frontend_work` to the existing refresh report and
labels its compiler work `cached_parsing_full_semantic_link_and_profile_rebuild`.
The outer report's old/new union-based invalidation describes changed image
facts; the nested report describes the actual cache invalidation and work. The
ordinary source-backed [Image Store](SEMANTIC-IMAGE-STORE-V1.md) remains a cold
source-rebuild store and is unaffected by this in-memory optimization.

## Diagnostics and evidence still required

`SPX-G255` reports invalid cache requests or a raw-source refresh without opt-in;
`SPX-G256` reports source/cache/report capacity; `SPX-G257` rejects disagreement
with an independently admitted revision. Existing `SPX-G251` guards expected
image identity. Ordinary source, canonicalization, graph, type, link, and profile
diagnostics propagate unchanged. Oversized inputs are bounded before internal
copies, and diagnostics do not echo submitted source bytes.

Implementation owners are `src/project/incremental.rs`, the narrow preflight
and graph-build seams, `src/project/build.rs`, and `src/project/image_store.rs`.
Authored regressions in `tests/project/frontend_cache.rs` compare cold and
cached source/Workspace/graph/Image bytes; assert actual parser/formatter call
counts for unchanged, leaf, and provider changes; require complete signature
rechecking; check noncanonical/duplicate-source rejection and cache rollback;
reset on manifest changes; and exercise direct owned-source image refresh and
stale/failed refresh preservation.

Those regressions still need execution. Checked-HIR reuse, dependency-sensitive
incremental typechecking, warm cross-process loading, target work reuse,
incremental candidate application, and measured latency/memory benchmarks remain
outside this slice and are not completion claims.

The frontend build holds one complete current owned source closure after bundled
dependency expansion. Once all current-byte/module/invalidation guards finish,
that exact ordered closure moves into the ordinary Project builder. This handoff
does not copy its paths/source text, change cache authority or compatibility,
or change any source/counter/construction limits. Public borrowed input still
requires its initial owned copy; parsing, checked replay and final publication
retain their existing ownership and payment obligations. The narrow handoff
observation excludes construction of the original closure and makes no whole
build allocation or application-fit claim.

### Borrowed current body-reuse input

The private checked resolver can read the exact synthetic declaration view even
when a previous owning cache key exists. Full current-source verification runs
before the unchanged non-body environment and signature comparisons. Complete
key equality includes every owned Program field; a view is never a cache hint.
A newly published key still owns its authored declarations. Invariant desugaring
retains its owning fallback.

Only resolver staging omits old canonical loan and cleanup attachments from a
reused function clone. Capacity analysis then runs on ordinary lowered input,
and the existing loan, inventory and cleanup producers rebuild every attachment
before independent validation and publication. The saved resolution cost remains
charged; removed attachment storage is never refunded. Source controls compare
the old full clone through Drop and retain complete graph/image body-edit parity.
These controls await execution and establish no whole-build fit or latency claim.
