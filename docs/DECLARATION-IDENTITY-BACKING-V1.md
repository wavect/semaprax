# Declaration identity backing v1

Status: source checkpoint; current-head owning execution qualification pending.

Audience: compiler contributors and reviewers.

The private carrier has only valid text: CompilerStatic(CompilerDeclaration) from
the same closed compiler declaration set, or Shared(Arc<str>). The compiler tag's
const text() returns the exact original static spelling. The current target
size/alignment and Option footprint are required to be no larger than the former
String carrier; no precise reduced width has been measured or qualified. The
complete original String-sized carrier and its exact 64-bit assertions remain
independently compiled in ids/declaration_tag/before.rs. Equality, order,
hash, Borrow<str>, Display, Debug and codec wire consult exact text, never an address,
variant, fingerprint, budget or admission flag. Compiler constants grant no source,
prelude, layout or backend authority. Dynamic identities cannot select static text.

Legacy public new(Into<String>) remains infallible and explicitly unfunded. It does
not consult an ambient budget; borrowed input makes a temporary String before the
shared backing. Full dynamic construction migration remains open. No exhausted
unrelated budget can alter a pure expected-type query's declaration identity.

Private paid_borrowed reserves the shared backing on its supplied payer before
allocating and makes no temporary String. paid_owned additionally requires an already
owned/paid String; it reserves only the new backing while the old String remains
live, then releases that old owner. No refund or silent extra allowance occurs.
Refusal is Err outside the carrier, never empty text or a sentinel usable as a key.
The backing policy includes both counters, UTF-8 byte extent and alignment padding;
allocator observations pin that actual request separately from inline carriers.

Compiler Vec/Option/lifecycle/call constants use the closed enum. Existing physical
reservation routes and conservative text terms remain where retained by their
owners; static construction does not itself spend or reset a ledger. In particular,
flat-record lifecycle construction continues through ReplayBudget::reserve_bytes,
which must retain the current Selected/ActiveBuilder selection at integration.

DeclarationId codec preserves the former nested String tuple wire. Decode borrows
validated UTF-8 wire bytes, pays its decoder-local cap and then the caller's existing
active reservation before the backing allocation. Local capacity and owning refusal
remain separate; unchanged outer Diagnostic rendering is not claimed funded. The
private static representation is not serialized, so a decode returns ordinary
shared text without transferring compiler authority.

Ordinary stream-command receivers borrow the exact matching function identity already held by their resolved program. Missing selections retain the legacy detached constructor and pass through the original admission checks and diagnostic order. This reuse grants no command authority. Record-invariant presence probes borrow the existing index key instead of constructing a suffixed identity. Closed list, iterator, Option, Result and cleanup spellings use compiler tags; source-authored equal text remains shared. Current-head executable and application qualification remains pending.

Graph set lookup/removal borrows str keys directly. Existing source association,
canonical replay, cache equality, failure priority, ceilings and forecasts are
unchanged. Shared clones allocate no identity payload; existing conservative clone
forecasts remain until a separate owner proves a reduction.

## Authenticated local callee forecast

The final uncached mode-six source forecast has a separate short-lived local
callee certificate. This source batch requires executable qualification. It
does not treat the historical sixteen-copy envelope as sixteen actual
allocations, and establishes no application fit, net gain, RSS or speed claim.

The constructor proof has eight independently checked consumers:

| Consumer | Local ordinary callee representation |
| --- | --- |
| HIR expression | `resolve_expr` clones the held `DeclarationIndex::function_id`, moves it through `FinishCall`, then stores that same shared `DeclarationId`. |
| Declaration index | Function-name and declaration entries retain held identity clones once per declaration; the call adds no declaration text owner. |
| Type index | Nonnominal signatures add no callee type declaration; every nominal/result/cleanup slot remains charged. |
| Call index | `PersistentCallIndex` clones the callee into its sites and forward/reverse sets. Its separately owned expression-identity string remains charged. |
| Validation sets | Call verification borrows the held declaration/signature; all checks, diagnostic construction and work remain required. |
| Cleanup inventory | A call traverses arguments; inventory owns its original expression/caller/field identities, not fresh local callee text. |
| Cleanup plan | `finish_call` clones the callee into `StatusProducer::PropagatedCall`; it does not reconstruct its text. |
| Retained call edges | Workspace call edges and independent call-site text reconstruction select authored function imports. The certificate excludes every imported alias; graph call-set entries clone `DeclarationId`. |

Serialized text is independent. `graph::render_graph_json` deduplicates
borrowed callee text in a temporary `BTreeSet<&str>` while the resolved
function remains live. Agent views also borrow the selected identity text
when quoting calls and callers. The quoted output's `CappedString` payer
does not pay the temporary set. The final uncached retained-output core stores
`WorkspaceModule` without invoking this serializer. The separate
`workspace_graph/source_callables.rs` route invokes `graph::to_hir_json` only
after charging `synthetic_builder_bytes`' unchanged mode-zero full prebound.
That route, graph temporaries, bounded writes, output limits and every
cache/serialization allowance receive no discount. Modes zero through five and cached mode seven keep
their complete predecessor formula. Mode six removes only certified authored
local callee slots before the unchanged sixteen factor. It retains declaration
construction backing, every inline/Arc carrier, fresh expression identities,
BASE's three allowances, all string terms and all imported/default/generic
expansions. The independent whole predecessor projection remains compiled.

The certificate borrows the exact source program, provider slice, authored
index and its paid invoice owner, and authenticates the current builder ledger
before each use. A distinct source copy, provider/index or lender cannot reuse
it. Each target must be the exact explicit monomorphic local function under
the same module/path/identity; source equality is not pointer authority.
Lexical bindings shadow local functions. Prelude, interface, imported,
generic and nominal dispatch, closures, patterns, traversal lowerings and
unfamiliar AST shapes retain their old allowance. Bounded proof-work exhaustion
discards its count; physical refusal remains sticky. Preparation, directory
backing, receivers and teardown keep their complete new invoice even when
zero calls qualify. Cold losses and whole-caller deltas require actual owning
measurements, not subtraction of a source-derived expression alone.

### Modular signature ancestry (#3361)

A modular local-call proof session delays its record ancestry array until the first
nonprimitive result or parameter type (#3361). Its prepaid signature prefix
covers the header, primitive discriminants, parameter iterator and terminal
advance. Every result type still costs one logical visit. Each parameter
still costs a separate advance and visit. The first nonprimitive type and
the remaining iterator move to a separately prepaid record walk. That walk
retains the complete earlier ancestry and recursive checks, including cycle,
alias and provider checks. No type is visited twice. A record result can
cost more because the prefix and transfer are additional charges. The
signature proof alone grants no callee slot. Local binding, compiler-name
exclusion, ownership of the source and arity checks remain independent.

### Byte callees and temporary signatures (#3353)

The original mode-six estimate charged the entire extra callee slot for
`byte_len` and `byte_get`. The test-only observation starts with resolved,
validated calls. A spelling alone cannot distinguish lexical bindings,
imports, methods, generated calls or malformed inputs. No source selector or
admission credit follows from these examples.

| Consumer | Byte operations |
| --- | --- |
| HIR expression | `FinishByteOp` stores a compiler-static declaration ID. Cloning that ID requires zero text backing. |
| Declaration index | The operation adds no authored declaration. |
| Type index | The callee adds no type key. The `Option<u8>` result of `byte_get` and its prelude identities retain separate charges. |
| Call index | The site and forward set clone the static ID. The owned expression key stays charged. |
| Validation sets | Byte parameter validation and replay can consult the operation tag. They still check arguments and result types. |
| Cleanup inventory | Argument traversal retains its own storage and expression identities. |
| Cleanup plan | Neither operation propagates a failing call status. The #3353 baseline builder creates an owned temporary signature with the operation text in each parameter ID. |
| Retained call edges | A compiler operation has no authored function import edge. Clones in call sets preserve the static ID. |

In the baseline, `cleanup_plan/build.rs` calls `byte_ops::resolved_params`.
Each temporary `ValueId::intrinsic_parameter` formats the 14-byte operation
name, `.param.` and one digit. The active ledger charges 22 bytes for length
and 44 for get. The temporary vector, names, string buffers and shared ID
backings also occupy memory. The write debit alone does not establish a
separate bound on that storage. Removing the whole sixteen-copy allowance
would require proving a distinct payer or eliminating those temporaries
while preserving each write and refusal.

The `mode6_identity::byte_callee_tests` controls use the checked-in
`at_in` and `skip_space` bodies and contract, with and without a separate
provider. Increasing only the maximum ID width by one and subtracting the
independent prelude increment isolates the occurrence charge in both the
full and retained estimates, including the previous header calculation.
The printed four-slot envelope is a gross comparison with zero credit.
The controls also exercise exact and short payments and observe requested
allocation through drop. They make no application fit or RSS claim.

### Byte signatures in iterative cleanup (#3363)

After the monomorphic and arity checks, the iterative builder now carries
the operation tag for these two signatures in the existing call frame.
It obtains types and ownership directly from the compiler table. The
recursive oracle keeps the owned construction. The iterative path still
charges each parameter ID write in order, including optional floor misses
and sticky refusal. It changes neither the forecast nor the replay checks.

The `call_parameter_tests::byte_frames` controls compare the old and new
carriers through drop, the complete staged plans, and the ledger at every
limit and floor through one byte above the signature debit. These measure
requested allocations within the observation window. The full callee
allowance remains in both estimates.

### Direct byte reads in the final uncached estimate (#3353)

After #3363, a direct compiler call on the unique first borrowed slice
can omit its one static callee text slot. The original characterization
still runs with this rule disabled. The proof uses the existing complete
binding, owner and method checks. It requires an explicit monomorphic
function, no imports, interfaces or declared types, at most 32 functions,
no colliding name or operation ID, ordinary call spans and no type arguments.
A get index must be a usize literal or a unique unshadowed usize value
parameter among at most eight parameters. Uncertain calls retain the slot.
The expression and operand identities, existing scalar result calculation,
nominal Option result, shared carriers and live ID writes stay independent.

Ordinary replay borrows the operation tag. Selected retained replay
independently prepays parameter storage, the exact temporary string and
shared ID backing, names and type clones in `typed_storage::static_params`.
The recursive owned construction is a test oracle. Candidate descriptors
are outside this uncached build.

Both estimates pay `byte_reads::STEP` before each attempted proof, including
misses. On a 64-bit host this is 208 bytes per attempt per estimate. The
`byte_callees_reconcile_document_slots_scratch_and_real_hir` control requires
26 of the 28 calls in the checked-in JSON document module to qualify. Two
gets use local indices. At width 30 this would remove 12,480 bytes from
each estimate and add 11,648 bytes of scratch across both. The invoices
are separate. A miss can cost scratch without saving any retained bytes.
This calculation establishes neither application admission nor an RSS change.

## Ordinary empty-renewal branch clone

The ordinary ActiveBuilder path-state branch receiver has a separate empty-map
constructor. Before publishing a borrowed payload it proves the current renewal map empty and pays producer,
outward-result and receiving borrowed-view controls and all cloned payload
backing. Compound types keep the original type census scratch. Atomic type tags
have no child containers and use a closed stackless clone census instead; no
cursor is constructed or charged for those tags. Its affine borrowed view
contains the other seven state fields and cannot name the renewal map. The
receiving constructor creates `BTreeMap::new()` and copies every other field;
it has no map to clone. Nonempty maps, selected reservations, independent oracle
accounts and unobserved replay retain the complete original clone and census.

This tightens a conservative reservation bound and avoids the atomic type
census's fixed stack cursor. On the pinned standard library
the original empty-map clone already makes no heap allocation, including after
history removal; no runtime-allocation, RSS or speed improvement is claimed.
The new constructor makes that absence explicit independently of map clone's
internal representation. Its new borrowed controls remain charged. It neither
subtracts from the old census nor refunds a debit, changes a ceiling, resets work
or omits a semantic replay. The original branch-history work request remains at
its original position before physical receiver selection.

`cleanup_plan::replay::path_join::storage::empty_renewals::tests` owns full
eight-field parity, all atomic type tags, both measurement orders, independent
requested-layout counts, unchanged work, complete result/budget Drop, every reservation frontier,
exact/short/zero and sticky retry. Selected and nonempty negative controls retain
their old receiver. These current-source owning tests and whole-application fit
remain unqualified until exact-head CI executes them. The small local standard
library smoke exercise covers the copied constructor body and field parity only.

## Ordinary atomic body control-key clone

The ordinary ActiveBuilder ownership join separately selects a present `Body`
staged result whose type is one of the same closed twenty atomic tags. Its
immutable affine payload borrows only the five actual control-key fields;
renewal, live-order and conditional-variant containers cannot be cloned through
that payload. Before publication it pays both borrowed views, the outward
Result, the returned key carrier, and all returned-place projection backing.
The receiving constructor preserves pending and selected failure, the complete
staged result, publication state and returned source in their original order.
It constructs no type-walk cursor because those exact types have no child
containers. This is a narrower physical constructor, not type admission.

Absent results, compound types, every residual-result variant, selected/oracle
payers and unobserved replay retain the complete original reserve-and-clone
route. The original join work request, grouping, tree insertion, state replay,
limits and sticky failures remain unchanged. No debit is subtracted or refunded.
This changes the conservative reservation and avoids a fixed stack cursor;
heap request, RSS, speed or application-fit improvements are not established.

`atomic_controls::tests` retains the complete independently compiled old tuple
receiver, checks all twenty tags and all five fields with both measurement
orders and populated histories, independently prices the complete new request
sequence, measures through result/budget Drop, and exercises exact/short/zero,
every request frontier, sticky retries and the original-route exclusions.
These actual-HIR owning tests require exact-head CI execution; a small local
constructor smoke is not a compiler integration or full-funding receipt.

Authored owning controls cover old owned-String trait/wire parity, all empty/NUL/
Unicode distinctions, duplicate independent backings, static/shared equivalence,
borrowed and already-owned overlap, zero/exact/one-short refusal, sticky same-ledger
retry, last-owner Drop, decoder-local/owning cap separation, exhausted-budget pure
queries and graph key lookup. Their allocation scopes are narrow identity scopes,
not whole resolver/replay/graph funding evidence. Literal constructor source controls
cover only named migrated domains. No full OPT785 completion or fit claim follows.

Clone-only replay precharges price no DeclarationId text backing: both valid
static and shared variants retain their existing storage. Type-argument and
function-parameter Vecs, boxed result types, projection/case/flag directories,
renewal carriers and String-backed FunctionInstanceId clones remain charged.
The path-state clone census retains its original depth/work bounds. Zero-byte
clone requests still consult the same payer and cannot reopen a refused ledger.
Mixed retained-owner capacity, fresh construction, decode, source forecasts and
literal compiler/runtime ceilings are unchanged. Narrow authored observers cover
static/shared clone requests, nested type and conditional-state clone backing,
and real selected setup through exact/one-short refusal, zero retry and Drop.
These source controls await execution; they establish no application fit or
whole-validator/engine funding claim.

## Initial index explicit reservation seam

Initial index construction has a private callback route that requests only
actual shared identity backing bytes from the caller. It constructs the exact
borrowed source spelling internally; the callback cannot supply an identity or
verification authority. All ten original construction positions, metadata
mutations, duplicate/type/layout errors, and semantic diagnostic ordering remain
in the shared implementation. Identity refusal returns the exact caller error
inline and drops the partial index; it constructs no Diagnostic or report Vec.
The ordinary infallible wrapper remains explicitly unfunded.

The two owning controls compare the complete saved index and literal seventeen
initial identity requests, preserve empty/NUL/Unicode/duplicate behavior, and
observe full constructor/partial-index Drop. Their selected physical ledger pays
only identity backing; other index map/name/type storage and original owned
semantic diagnostics are not asserted paid by that ledger. Resolver activation
remains pending an actual caller-owned reservation and outward fixed report
boundary across verification and both invariant passes. No callback presence
changes source admission or makes an unsafe mutated index a verified subject.

### Private explicit resolver caller (identity-only, not public activation)

The private `hir::identity_resolution` route preserves source verification and
both invariant-resolution passes. It carries `Identity(E)` unchanged and uses
one caller callback for all initial index identities; source and semantic
errors retain their legacy owned channels. SourceIndex construction remains
before index construction in each pass. Ordinary public activation is described
separately below; this private callback API remains unchanged.

`bounded_output::identity_reservation::IdentityReservation` captures the
existing ActiveBuilder budget Rc without allocating a new budget. Before any
identity request the caller reserves its actual inline carrier, one Diagnostic
slot and the fixed 48-byte outward message. Setup refusal is Copy-only and
creates neither report nor diagnostic. Exact report capacity is checked before
publication; allocator excess is debited then refused, never normalized.
Identity reservations use that exact owner and cannot spend after its scope or
inside a nested budget. The existing first sticky receipt survives; publication
moves the paid String and Vec unchanged. No refund or new allowance is issued.

The two-pass tests observe partial-index Drop and original source error
priority. The report tests separately observe actual acquisition, first
identity refusal, zero/positive retries, publication and Drop, plus exact and
one-short setup. They do not assert payment for source verification, index
maps/names/type payloads, invariant cloning, resolver scratch, legacy semantic
errors or the complete public diagnostic pipeline. Public activation and those
remaining funding obligations stay open.

### Ordinary workspace module resolution (initial index identities only)

The actual non-hit module resolution in `workspace_graph` now acquires one
`IdentityReservation` on the resolved-core ledger before either the selective
or fresh route and forwards that owner through `resolve_checked` (owned input,
function reuse) or `resolve_source` (borrowed input), including both invariant
passes. Cache hits charge the stored full resolver residual without acquiring
another owner or building an index. Setup refusal stays Copy through the
`workspace_graph::identity_resolution` receiver and is adapted to the legacy
`Vec<Diagnostic>` layer only outside it; that outer graph/report layer remains
unqualified. Public `hir::resolve`/`analyze` stay explicit unpaid legacy.

Only the initial `DeclarationIndex` identities are paid by this route. The
resolver's current `held_identity` queries share carriers already constructed
by its exact pass index; they create no fresh identity backing. Genuinely new
agent/generated identities, other initial-index callers (selected fused
candidate, byte partition, compiler prelude link), source/semantic diagnostics
and operation constructors remain outside this payment scope. No
whole-resolver funding claim is made.

### Ordinary analyzed caller activation (identity-only)

With an existing ActiveBuilder invocation and enough backing for the exact
identity/report setup, public `hir::analyze` now uses one captured affine owner
for both initial declaration-index passes. Original source verification still
runs first. Clause inventory, SourceIndex and compiler prelude discovery keep
their original order before acquisition and the first identity request. Each
identity is constructed internally from the exact borrowed current source text;
no callback can supply an ID or bypass ordinary validation. The second invariant
pass keeps the same owner and sticky first receipt.

A late identity refusal moves the already-paid capacity-one diagnostic Vec and
literal text directly into Analysis. It does not pop the report and allocate
another outward Vec. Successful construction also removes the former temporary
String copy before each shared backing allocation. Both original source warning
behavior and semantic error replacement remain unchanged.

The strict private verified constructor acquires its owner before constructing
inventory, so initial refusal is inline and allocates no inventory backing.
The public compatibility receiver keeps its original inventory-first order;
this private constructor control is not evidence of zero-allocation public
setup refusal. Public zero/short-setup calls retain
their original legacy diagnostic route; allocator/capacity setup refusal also
uses the legacy receiver on the already-refused ledger, lending the same held
invariant inventory and helper index rather than constructing them again. This
setup-only outward channel remains an explicit OPT781 gap, not a funded report.
Calls without an active owner preserve the old infallible index receiver. There
is no fresh ledger, additional allowance, refund, profile selection, source
forecast adjustment or physical identity sentinel.

Authored controls compare full current HIR/diagnostics with the saved ordinary
analysis across both invariant passes; a literal 29-request source census pins
removed temporary text and new report backing through complete Drop. Actual
public late refusals pin exact/one-short first identity requests and zero retries,
plus prepaid report pointers at the shared caller seam. Setup/source precedence
and the original nested/detached-owner controls remain. These are same-process,
source-only controls, not executed current-head or cold-static evidence.

This activation pays identity backing and its refusal report only. Source
verification, invariant cloning, SourceIndex proof storage, index maps/names/type
payloads, resolver continuations and legacy semantic diagnostics retain their
existing separate owners or open gaps. It establishes neither whole-resolver
funding nor an application fit claim.

### Borrowed canonical type-fact cache queries

Flag-only queries preserve the current cache's complete byte-key ordering and
arbitrary cached facts. A private heterogeneous ordered query streams the exact
existing key bytes without copying text. Zero-argument nominal keys borrow the
current identity directly. Compound keys prepare a borrowed fixed-stack plan
with at most 64 nodes/depth, 65,536 encoded bytes and 256 census visits; overflow
uses the unchanged owning `identity_key` receiver. These optimization bounds do
not restrict admitted types or substitute for current-HIR validation.

The plan holds 64 optional borrowed nodes; each comparison has 64 optional cursor
frames and a platform-bounded decimal buffer. There is no recursive Rust walk,
heap directory or whole-cache scan. Comparisons restart their byte cursor, so
CPU cost is proportional to compared key bytes times ordered-cache comparisons;
the old route constructed one owning key first. Both representations retain
exact Unicode/NUL bytes, decimal lengths and current cache-first precedence.

The saved owning builder remains the byte/verdict oracle with adequate backing.
Its compound `CappedString` can truncate after a physical refusal; that truncated
key is not a semantic authority to preserve in the allocation-free route.
Existing caller refusal stays sticky and must still prevent publication. This
query change neither pays the remaining compiler storage nor changes forecasts,
quotas, wire keys, fresh identity construction or validator admission.

The full owned `type_facts` API uses the same exact cached-key query. A hit still
clones and returns the complete `TypeFacts`, including its mandatory owned layout
String. A miss performs the original recomputation; optimization overflow uses
the original key builder. The full prechange API is retained under `cfg(test)`
as an independently callable owned-key oracle, and allocation owners that claim
old key requests call that saved API explicitly. Scoped test-only old-key policy
also compares complete ordinary generic/invariant diagnostics and resolved HIR.
No production policy switch or new public receiver is introduced.

## Late Agent identity producers

`hir/resolve_program/agent_identity` preserves the complete Agent carrier and
its original agent/type-role/operation/model-wait identity order. The explicit
resolver and ordinary analyzed resolver pass their existing identity owner
through this late construction point in both invariant passes. Each borrowed
source spelling reserves the complete shared backing before acquisition;
identity refusal remains separate from the unchanged semantic diagnostic.
Project lowering and the compatibility resolver share one infallible
callback. It copies borrowed text into shared backing without consulting a
payer. Name, runtime JSON, role vectors and source associations keep their
original owners. The complete frozen resolver and Agent builder remain
independent controls.

On the source-authored scalar Agent fixture with a model-wait helper, a local
Rust 1.98.0 comparison measured the builder through drop. Removing the 14
temporary strings reduced allocations from 37 to 23 and requested bytes
from 2,918 to 2,590. Peak live bytes stayed at 2,590. The paid and unfunded
builders requested the same physical storage. Only the paid route reserves
identity backing on the caller's ledger.

ARC strong-count and scoped task/scope/failure queries borrow exact str keys;
known cancellation reuses the held scope key after the original authentication,
completion and unknown-scope checks. Their complete frozen model receivers,
trace and receiving-Drop controls remain compiled. Function-reference and
generic callback owner keys reuse the same resolution pass's held function ID.
Infallible public model constructors and other dynamic producer domains retain
legacy behavior. These source-authored controls await focused execution; they
do not close OPT785 or establish whole-pipeline funding or application fit.

## Retained generic-instance comparison

`hir/ids/instance_match.rs` compares exact canonical bytes at the five retained
instance predicates in `validation.rs` and `validation/generic_template.rs`.
It emits the original namespace, UTF-8 template byte length, exact template,
original argument count, and each decimal key-byte length followed by a colon
and the complete key. Retained bytes are neither parsed nor normalized.

The independent allocating `FunctionInstanceId::derive`, public
`ResolvedType::identity_key`, and ordinary `CappedString` remain unchanged.
Construction and the separate reachable-instance authentication before seen-set
suppression still use them. The checked producer in `hir/nodes/instance_key.rs`
retains the complete original iterative traversal, argument order and owned
key Strings. It adds one root completeness destination, rather than per-child
status storage or a second traversal. Its nominal writer explicitly observes
actual sink refusal through `bounded_output/checked_string.rs`; even a silent
reserved-floor omission cannot authenticate a forged truncated key. The first
omitted write selects its real request/site as required refusal once; an
already selected absolute refusal remains first. All later key producers and
formatters still execute. No global sink policy or ledger layout changes.

A required admission pays actual comparison-carrier/header and one-use failure
controls before forming the writer. Per-argument completion references and each
tracked nominal writer are admitted before formation; refused admission uses
the complete original producer for the remaining work with completeness false.
Each actual comparison formatting write separately pays its predicate/slice
controls; no formatter chunk count is assumed. These are legitimate earlier
metadata refusal frontiers. Final acceptance requires exact bytes, no mismatch,
and complete key production. No redundant final ledger capture is necessary.

Removing the encoded-tail and final-ID buffers does not claim remaining key
scratch, identifier cloning or diagnostic routes fully funded, nor that any
application fits its unchanged ceiling. No debit is refunded, reused as credit
or converted into a fresh allowance. Duplicate insertion and surrounding
optional/template predicates retain their original short-circuit positions.

The existing lib harness holds grammar/all-type/forgery, exact/short/zero,
sticky/floor (including a forged silently truncated nominal key), real
key-visitation and full-Drop observations. A test-only selection executes the
complete original allocating equality at all five sites for whole-validator
Diagnostic and graph comparison. It supplies no production dispatch or cache.
All new execution and actual application benefit remain pending.

### Remaining inference target reconstruction (source-only #785)

The same-pass generic argument inference and ordinary call-signature target
owners now clone the exact identity already held by their DeclarationIndex.
The original initial-index payer and full generic argument/instance producers
remain; no new backing, payer, credit or identity authority is created here.
The public infallible constructor and remaining dynamic migrations stay open.
Complete old construction-policy parity, original-payer zero/short/exact refusal
and through-Drop allocation controls are authored in the existing held-resolver
owner; execution and application/live-agent comparisons remain pending.

### Closed Vec, Box and stdin inspection identities (source-only #785)

The existing closed compiler-identity policy now also carries the original
VecOp, BoxOp and stdin PureOp enums. Their exact op.id() spellings replace
String/Arc reconstruction only after the original receiving guards. Complete
owned identity/wire and frozen producer controls remain independent; no new
payer, refund, cap, dynamic identity route or admission authority is introduced.
Focused compilation/execution and actual application measurements are pending.

## Borrowed workspace top-level identity text (source-only #785)

Status: authored source candidate; compilation, focused execution and actual
physical observations remain pending. No quota defect, application gain or
full #785 closure is established.

The two existing workspace declaration-fact receivers use an immutable text
view of the exact root selected by `shape_identity::top_level_declaration`.
Its walk, missing-owner stop, every source/declaration comparison and both
complete shipping caller bodies are unchanged. The index and candidate are
borrowed together through the view; neither a reference cast, global owner,
mutable registry nor pointer authority is introduced. The private view retains
`as_str`, so receiving validation and its diagnostic order do not change.

`bounded_output::borrowed_clone_view` uses the identical `active()` followed by
private `reserve()` sequence as the complete original `budgeted_clone`. It
retains the original text-length debit, optional-floor behavior and sticky
selection, then returns the input or literal empty text. `reserve_active` is
not an interchangeable implementation: its positive optional reservation may
spend after sticky refusal. An empty view continues through the original
lookup and selects the same G173 diagnostic at the same semantic frontier.
No allocation is granted by the view and the original allocating constructor
API remains unchanged. No debit, forecast, carrier tariff or cap is reduced.

Actual and formal index/candidate/current/owner/parent roles are unchanged.
The borrowed primitive's result and receiving text replace the original
String slots; the root view's result and both receiving `top` slots replace
the original DeclarationId slots. Compile-time size and alignment assertions
cover each changed carrier and its `as_str` receiver. They allocate no bank,
create no quota and grant no credit for unused bytes. All original String and
DeclarationId slot prices remain, and the separate actual heap costs vanish
only because those temporary owners are not formed. The complete typed role
correspondence is retained in the owning source packet.

The original String copy and Arc backing overlap was `L + B(L)`, with
`B(L) = shared_backing_bytes(L)` (both counters, UTF-8 bytes and alignment).
The candidate forms neither temporary. Authored narrow observers measure the
complete helper result Drop, both complete caller receiver/result Drops and
both old/current observation orders; common parsed sources and input HIR are
held outside the paired caller scopes and disclosed. Measurements are not
inferred from those formulas. The original source-length reservation stays
`L` on both routes. Clone-only or legacy API contexts are not globally repriced.

The enclosing compact builder prebound includes complete fixed structure,
string-copy and identity-occurrence bounds. The identity-carrier count names
ExpressionId carriers; the declaration identity factor also names validation
sets and transient maps. There is no complete disjoint attribution of this
old temporary Arc to those aggregate terms here, and no measured shortage is
claimed. This optimization removes redundant physical work independently of
that unresolved attribution audit. Legacy public/nonpayer construction and
all other dynamic migration requirements remain separate and open.

The packet `docs/evidence/borrowed-top-level-identity-785-20261017/` retains
complete 886 predecessor sources, compiled original helper, whole compact
receiver and whole ordinary receiver, exact import/include inverses, original
historical callers on the old helper, and a complete raw-source child join.
Authored controls include every declaration kind, NUL/Unicode/empty text, live
owner roots and missing parents, zero/exact/short/floor/sticky/nested/restored
budgets, all six diagnostic fields, original empty/G173 priority, physical
backing overlap and complete Drop. Exact source custody is not a runtime PASS.

## Closed-tag candidate, issue #891

Status: SOURCE ONLY; actual target layout, executable qualification, application
budget effect and measured benefit remain pending. The 24-to-16-byte hypothesis
is unmeasured. No claim follows from Rust enum niche expectations.

Only the private compiler-static payload changes: it retains the existing Copy
CompilerDeclaration tag, whose const text method yields the same static bytes.
Dynamic Arc construction, shared backing layout, byte-based traits and codec are
unchanged. Static/shared equality cannot grant source or backend authority.
The legacy public constructor remains infallible and explicitly unfunded.

The complete old DeclarationId implementation and codec are independently
compiled; the whole original ids.rs and width/backing controls are archived in
docs/evidence/declaration-tag-identity-20261018/. The original 24-byte layout test
keeps its entire body on that real old producer. Additional current controls
exercise all closed tag families, mixed dynamic/static traits and wire, genuine
shared allocation and exact/short/zero/floor/sticky refusal, old/new owned backing
overlap, complete Drop, actual Option/layout and Vec allocator equations. No
precise new width is asserted before the compiler and owning allocator run.

All sizeof-based receiving terms continue using actual typed layouts; identity
backing, text-copy terms, expansion factors, bookkeeping and 64MiB limits remain
unchanged. No historical source or baseline fee is inflated. Three raw inventories
join both complete new test modules, with whole-before inverses and unchanged
line counts. Final source custody and target-specific footprint promotion belong
to the combined qualified batch.

### Initial identities returned by source Agent compilation

The public `project::compile_source_project_agents` and its single-program
wrapper return owned Agent, type-role, operation and optional model-wait
helper identities. Since `017449b04`, the standalone lowerer constructs
shared backing directly from each borrowed spelling. This removes the
temporary String but leaves the initial shared allocation unfunded. Neither
public API accepts a reservation callback. The separate HIR resolver already
has a paid identity callback.

Before that change, an arm64 macOS Rust 1.98.0 probe called the public
single-program API on these repository sources. For each returned identity it matched the
live allocation containing its UTF-8 bytes and the preceding temporary
String, which was freed immediately after shared backing construction.

| Project fixture | Returned identities | Initial shared backing, requested bytes | Temporary spellings, requested bytes |
| --- | ---: | ---: | ---: |
| everyday-agent-project | 13 | 592 | 329 |
| everyday-agent-v2-project | 13 | 624 | 368 |
| offline-repair-model-wait-project | 13 | 560 | 316 |
| routed-agent-project | 13 | 560 | 316 |

These figures cover the first allocations for the returned IDs. The probe
parsed each source before the observation. The production library SHA-256
was `060bc186d6dafc5b566cb626a60a1b13b7582f6340616cbde61f603f2288cfed`.

Project preparation replays the source declarations against the selected
checked HIR Agents before publishing HIR clones. It checks the complete
selected sequence, including missing and extra retained Agents. A
funded entry for callers that require owned source results needs an explicit
caller payer, a refusal before each initial allocation in source-field order,
and error propagation through complete Project preparation. The public
infallible DeclarationId constructor cannot supply that contract.

## Owned-frame checkpoint and recovery inputs

The v1 checkpoint, v2 checked wait, recovered authorization and resumable
channel decoders share the same exact-spelling lookup. When a checked index
contains the requested spelling, they clone its immutable ID. Without a match
or an index they copy the borrowed text straight into unfunded shared backing.
Unknown spellings survive until ordinary binding checks so a later malformed
field retains its original diagnostic priority. The program and checkpoint validators still check ordered
membership and types. Sharing an ID grants no restoration authority.

A local Rust 1.98.0 comparison compiled the readers from `fb14d8d46` alongside
the shared readers with the same sorted-key JSON writer on both sides. Each
fixture has one record and three fields. The allocator observed the complete
v1 input decode, the v2 fresh input copy, and the recovered authorization
decode including state validation. Inputs and the checked program were live
before observation. The table shows old and new counts or bytes per invocation.

| Reader | Allocations | Reallocations | Cumulative requested bytes | Peak live requested bytes |
| --- | ---: | ---: | ---: | ---: |
| v1 checkpoint input | 26 → 18 | 9 → 9 | 1,640 → 1,454 | 982 → 918 |
| v2 checked wait input | 30 → 22 | 8 → 8 | 2,015 → 1,704 | 1,021 → 917 |
| Recovered authorization | 57 → 49 | 21 → 21 | 4,151 → 3,840 | 1,021 → 917 |

These observations cover the checkpoint test fixtures only. They leave
reservation schedules, application caps and the initial identity funding
obligation unchanged. The tests independently check backing reuse, signed
input rejection, field order and the recovery rule for empty byte strings.

### Agent operation checkpoint record decoding

The standalone Agent operation checkpoint decoder receives a JSON document
without a checked program. It copies each record and field identifier directly
from the borrowed JSON text into its own immutable backing. The original
infallible allocation remains unfunded. Identifier validation, field ordering,
duplicate detection and error selection stay in their original positions.

A local Rust 1.98.0 comparison measured decoding and dropping one flat record
with Boolean fields. The input JSON was built before observation. Both
decoders returned equal values and freed every requested byte.

| Fields | Allocations | Requested bytes | Peak live bytes on both paths |
| ---: | ---: | ---: | ---: |
| 1 | 10 → 8 | 1,110 → 1,093 | 669 |
| 2 | 16 → 13 | 1,786 → 1,762 | 981 |
| 32 | 203 → 170 | 26,632 → 26,376 | 3,864 |

Each avoided temporary saved its identifier length in requested bytes.
These fixtures justify no change to application caps or reservation forecasts.

### Lifecycle role and Step binding

Both lifecycle compilers borrow the six type IDs and four operation IDs
from the definition until binding finishes. The iterative Step keeps the
checked state and result declaration IDs, including their existing backing.
Continue and Suspend share a record lookup. Each case still checks its own
identity and ordered fields before execution.

Standalone proposal derivation reuses the same resolved program, revision
and compiled definition when no builder budget is active. The proposal
compiler still validates the HIR. An active budget retains the separate
compilation and its charges. Linked programs retain their distinct source
association.

A local allocator comparison with c22fb01b9 measured complete standalone
compilation and copying the resulting canonical lifecycle JSON. In each
process v1 ran first, followed by v2. These totals include the proposal
reuse and initialization costs, so they do not isolate ID sharing.

| Fixture | Allocations | Cumulative requested bytes | Peak live requested bytes |
| --- | ---: | ---: | ---: |
| Single pass | 480,354 → 460,427 | 85,570,432 → 83,116,574 | 888,945 → 888,290 |
| Iterative | 88,038 → 64,447 | 11,690,496 → 8,909,433 | 389,300 → 211,122 |

Both canonical documents and twenty diagnostics for missing role identities
matched byte for byte. The lifecycle integration tests also compare the
proposal schema, digest and source binding with independent compilation.
These fixtures do not establish application cap or initial funding coverage.

## Native stage result identities

Ordinary and metered native calls reuse field and variant case IDs by exact
text from the checked program. Owned-frame inputs share the same lookup.
A hit supplies immutable bytes only. Unknown text still reaches the existing
binding checks, and malformed scalar values keep their decoding diagnostics.

A local allocation probe compared the decoders from `7e0f176ee` and this
change in one process. It held the resolved lifecycle test module, nominal
result IDs and hex strings outside each observation. The record carried
objective bytes 00ff, epoch 7 and budget 5. The variant carried Refused with
code 8. Both paths retained their result through measurement and made zero
reallocations.

| Decoder | Allocations | Requested bytes | Peak live bytes |
| --- | ---: | ---: | ---: |
| State record | 8 → 5 | 537 → 385 | 473 → 321 |
| Decision variant | 5 → 3 | 475 → 363 | 400 → 288 |

Both results matched. Inserting `é` at each byte boundary of both ASCII
inputs and passing each mutation to both decoders gave 728 matching debug
representations of values or errors. The physical native cleanup tests also
passed for record and active variant results. These measurements cover local
decoding only. Initial funding, cumulative reservations and application caps
remain separate obligations under #785.

## Retained workspace traversal owners

The validator for lowered `for own` statements shares the existing declaration
ID when it reconstructs the monomorphic execution ID. It still charges the
owner's UTF-8 byte length at the same point. A refused clone still yields the
empty spelling, including when a reserved floor leaves room for later work.

A focused local allocation probe held the owner outside the measured operation
and compared the previous text copy and reconstruction with the shared ID.
For `app.main` and `é:命`, two allocations fell to zero. Requested bytes
and peak live bytes both fell from 32 and 30 respectively to zero. The empty
owner went from one 16-byte allocation to zero. The regression test compares
the resulting ID, a subsequent one-byte clone, overflow, usage and first
refusal across 69 combinations of spelling, limit and floor. All matched.
Five workspace iterator tests also passed, including imported records and
source drift. This observation covers one validator operation. It grants no
reduction in application reservations or limits under #785.

## Detached interaction values and missing workspace types

The typed Agent carrier reuses an explicitly authored ID only when the index
contains the exact spelling. Without that owner, it copies the graph spelling
directly into shared backing. Workspace reachability uses the same constructor
for a missing root so the diagnostic still carries the original spelling.
Both fallback paths retain their existing unfunded allocation policy.

A local comparison against `3670c5095` projected the same decoded nested value
with two records, seven fields and an owned byte leaf. Removing nine temporary
strings reduced allocation requests from 22 to 13 and total requested bytes
from 1,525 to 1,435. Peak live bytes stayed at 1,435. Both values compared
equal and both runs released all storage. The committed test compares the
detached route with the indexed route so unrelated vector and leaf allocations
cancel out. The result leaves application reservations and caps unchanged.

## Initial declaration-index identities

The compatibility index and the two Agent lowering paths now use
`DeclarationId::unfunded_identity`. It copies a borrowed spelling directly
into immutable backing. This keeps the original unmetered behavior. A caller
with a reservation still uses its own fallible callback before allocation.

On the 17-request inheritance and variant fixture, the compatibility index
went from 255 allocations and 21,544 requested bytes to 238 allocations and
21,392 bytes. Both peaks were 11,497 bytes. The local comparison included
index teardown and excluded source parsing. The paid index produced the same
physical observations and still reserved every backing in order.

The tests retain the previous temporary-string callback to isolate the
earlier 21 repeated lookups from the 17 initial requests. The two-pass
invariant test also uses that callback on both passes when checking the
original 29 temporary strings. These measurements do not establish funding
for other index storage or a new application limit.

## Missing function and workspace root selections

Exact matches still borrow a resolved function ID or clone the workspace
map key without allocating. For a miss, both selectors copy the spelling
directly into shared backing for the existing diagnostic. This allocation
remains unfunded. Selection order and admission checks stay unchanged.

A local comparison with the legacy constructor for `missing.λ` reduced
requests from two to one and peak live bytes from 42 to 32. The empty
spelling still requested 16 bytes once. Focused controls cover embedded
NUL, multibyte and decomposed spellings. These measurements cover the
selection itself and establish no application-level budget change.

## Sort-key field identities

Source and resolved descriptors use the same ordered selector and final
reservation. The [source verifier](../src/source_verify/sort_keys.rs) and
[workspace projection](../src/workspace_graph/expected_projection/sort_keys.rs)
need only the encoded sort identity. They validate the entire selector,
then replace each name in its bounded array with a borrow of the first
matching source field's stable ID. Duplicate checks apply to selector
names. Equal ID bytes on distinct fields in a detached declaration do not
authorize a new rejection or a different lookup. The descriptor and output
reservations still occur separately, in order, before encoding.

Field uniqueness and scalar updates also borrow one source field ID after
authenticating the single ascending selector. Uniqueness still checks the
first field with that ID against the name and excludes the legacy two-Bytes
carrier. Update validation pays the sort and update descriptor reservations
only. Workspace replay also pays for encoding the update. Uniqueness pays
for encoding in both consumers. The [single-key controls](../src/vec_ops/sort_keys/source_field_tests.rs)
retain the owned constructors as test oracles, including their unfunded ID
allocation, and compare complete reservations and heap requests through
release. Resolved lookup continues to clone the held ID.

The [comparison controls](../src/vec_ops/sort_keys/source_identity_tests.rs)
observe derivation, encoding and release on one through eight keys and a
ShiftSim record, with inputs and the comparison wire outside observation.
They compare requested backing separately from logical reservations.
The descriptor forecast and application limits are unchanged.

A local comparison against `2a00377b9` selected one through eight fields
of an eight-field record with IDs `sort.é0` through `sort.é7`. With all
eight selected, source derivation and encoding requested 13 allocations
and 867 bytes, down from 21 and 931. Both runs had one reallocation, a
peak of 859 live bytes and a cumulative reservation of 760 bytes. The
budget comparison covered every limit from zero through one past the
successful debit with floors of zero and five. Replay and position checks
included stale identifiers and trailing data. The application caps and
the funding status of source IDs remain unchanged.

## Record invariant and checkpoint identity lookup

Record invariant rewriting, channel decoding and owned-frame decoding share
`DeclarationIndex::reuse_or_unfunded`. Only exact stable ID bytes select an
existing identity. A detached index can associate that ID with another name.
The invariant pass still checks copy facts, and the decoders retain unknown
spellings until their normal binding checks.

The isolated lookup allocated zero times for an indexed `item.é` and once
for a miss or absent index. The fallback remains unfunded. The rewrite
matches an independent owned-ID implementation on six detached indexes.
These observations do not change any application cap or forecast.
