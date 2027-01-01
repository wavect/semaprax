# Workspace Semantic Graph v1

Status: versioned bounded reference; the completion matrix owns product status.

Audience: workspace tool authors and compiler contributors.

Workspace Semantic Graph v1 is a bounded, canonical, read-only view of one
authenticated Semantic Workspace v1 generation. It checks the complete managed
set before selecting the entry closure: the entry module and its transitive
providers, reached only through explicit direct `use function` and `use type`
edges. Reverse consumers, disconnected modules, implicit imports, reexports,
stubs, and synthetic main declarations are excluded.

## Imported function values

The independent source check compares imported dependencies with resolved
expression identities. It recognizes an imported function alias used as
the entire initializer of an immutable let in the outer function body.
The identity uses the statement's original ordinal, `body.sN.value`.
Parameters and earlier lets take precedence over imports. A new let only
shadows its name after the initializer. The reference itself adds no
direct call to the published graph. [Editor module review](EDITOR-CALL-SITES-V1.md#module-review-and-checked-rename)
reports the reference and resolved local invocations separately.
Unmatched dependencies still produce `SPX-G173`.

## Imported owned byte results

An ordinary internal Project call can return `Option<Bytes>` or
`Result<Bytes, i64>`. The function and any nominal byte record in its
signature need explicit direct imports. Aliases change local spellings while
the graph retains the provider and parameter identities. A provider can
consume an owned `Path` and return its bytes on success. The caller can
match the result with `match own` and take the payload exactly once.
See the [directory discovery example](../tests/project/standard_library/filesystem_v3_sources/list.spx).

Admission is limited to these compiler-owned result shapes, with ordinary
scalar parameters, owned bytes, borrowed text or byte slices, or admitted
byte records. A profile still checks the exact linked closure. This rule
grants no public Web adapter or permission to return a borrowed view.
The signature projection uses `None` or `Err { error: 0 }` as a temporary
allocation-free body during analysis. Execution uses the authenticated
provider implementation, with its own contracts and cleanup plan.

## Calls in class methods

A class method that calls an imported function, in its body, `requires`, or
`ensures`, is the caller of an ordinary `call` edge. Three validators read these
edges from the class declaration, as they do for plain functions, and each
refuses a missing, forged, or redirected one with `SPX-G173`:

| Compared | With |
| --- | --- |
| resolved method body | authored method |
| graph edges | authored method |
| graph edges | retained method body |

The declaration index and the declaration reconstruction compare declarations
only; they see no call edges of plain functions or of methods. An imported
call may also stand in the receiver (`.arg.0`) or an argument (`.arg.N`, from 1)
of a method call, in a method or in a plain function. A type reference
in a method uses the same paths as in a plain function (`function.<id>.param.N`).

## Classes that extend a class

The name of the parent is a type reference with the path `type.<id>.extends`. If
another module declares the parent, it is an ordinary `type_reference` edge. An
inherited member keeps the identity and the owner of the class that declares it.

Three validators derive each class again from the authored declarations of all
modules, and each refuses a graph that disagrees with `SPX-G173`:

| Validator | Reads |
| --- | --- |
| declaration index | resolved modules |
| declaration reconstruction | resolved modules |
| retained declaration shapes | retained modules |

They compare the parent, the members (those of the furthest ancestor first, with
identity, name, position and type), the declared methods, and the method that each
method call and each `super` call reaches. The linker has no sources. It requires
that a class starts with exactly the members of its linked parent.

All three use one derivation. The declaration index also reads the declarations a
second time with separate code. This reading shares nothing with the derivation:

| Fact | Readings |
| --- | --- |
| parent, up to the furthest ancestor | 2 |
| member count, order, identity and name | 2 |
| target of each `super` call | 2 |
| member type, position number and source span | 1 |
| list of declared methods | 1 |
| target of a method call that is not a `super` call | 1 |

An error in the derivation of a fact with one reading would pass all three
validators.

An importer must import every ancestor whose name it needs, so the class of a
third module imports its parent and its grandparent. The importer keeps the
signatures of the methods. If a contract or a body of an imported class
may name something of its own module, the importer sees a placeholder body; the
program always runs the body of the declaring module.

## Records and variants of another module

A scalar Project may import a type with `use type` if all its members are Copy:

| Imported type | Result |
| --- | --- |
| class | admitted |
| record of Copy scalars, or of such records and variants | admitted |
| record with a Copy `Option` or `Result` member | admitted |
| variant whose payloads are such values | admitted |
| type with a `string`, `Bytes` or other owned member | refused, `SPX-G172` |
| type with a type parameter | refused, `SPX-G172` |
| record with `requires` clauses, in every profile | refused, `SPX-G172` |

The importer builds, reads, updates and matches the value like a type of its own.
The three validators above compare every record and variant with its declaration:
the cases, and the identity, name, position, span and type of each member. The
types of a declaration with a type parameter are not compared. A second check
requires that the importer states the same shape as the declaring module.

## Generic functions of another module

`use function @id("a.pick") from app.pick as pick;` may name a generic function,
and the importing module calls it with its own type arguments, `pick<i64>(1, 2)`.
The function must be complete in itself:

- each parameter is by value, and it and the result are a scalar or one of the
  type parameters;
- the body and the contracts use literals, parameters, locals, operators, `if`,
  `let`, assignment and `while`, and call only operations of the language. A call of
  a function that the module declares or imports is refused with `SPX-G172`, and so
  is an importer that has a function of the name of a called operation.

For another generic function, import an ordinary function that calls it. The
instance has the identity that derives from the function and the type arguments,
and belongs to the module that declares the function. Modules that need the same
instance share it, whatever name the import has.

## `Option` and `Result` between functions

A function of a scalar Project may take and return a Copy `Option` or `Result`, in
its own module and across modules. The linker adds the declarations of the
compiler only to a program that names one of the two.

| Signature type | Result |
| --- | --- |
| `Option` or `Result` with only Copy scalar arguments | admitted |
| `Option` or `Result` with an `Option` or record argument | refused, `SPX-T223` |
| `Option` or `Result` with a `string` argument | refused, `SPX-G172` or `SPX-G174` |
| record, class or variant | refused, `SPX-G172` or `SPX-G174` |

The declaration index and the reconstruction compare both types, as every resolved
module states them, with the compiler's own declaration: parameters, cases, and the
identity, name, position and type of each member. A retained module may not declare
them at all.

## `return` beside calls, records and imports

A `return`, `break` or `continue` that keeps its place in canonical source, such as
a `return` in an arm of the final `match`, needs the facts of a complete program.
A retained module holds only its own functions, so the graph links the retained
modules once more into one program. Linking derives every loan, cleanup and exit
fact again from the function bodies and validates it.

This program answers for a module only if each function the module retains is equal
to its linked counterpart. A changed cleanup plan, exit target or exit kind has no
such counterpart and keeps the refusal `SPX-G410`. If the workspace does not link
as a whole, the graph links the module with only what it reaches. A module of scalar
functions without calls keeps its own, narrower check. The regressions are in
`tests/project/match_arm_returns.rs`.

A module that also has `str"…"` literals has a closed check of its own first. It
compares every function with facts taken from the source, and covers scalars, text
views, flat records and pure imported helpers. The linked program answers for such
a module only when the retained declarations show that the closed check does not
cover it:

| Outside the closed check | Examples |
| --- | --- |
| own module, and the capture recorded that it declined | `Option` or `Result` in a signature, generic function, variant, record with an `Option` field or more than eight fields, function value as a parameter |
| imported helper | `return` in its body, `string`, `str"…"` literal, recursion, generic call, `Option` inside the body |
| imported type | record with an `Option` field, variant |

The literals are compared with the source in either case. Everything else that has
source facts is compared with them too, and every function of the program must
equal the one its module retains. All of these keep the refusal `SPX-G410`: absent
facts that the capture did not record as declined, a record that claims so for a
covered module, a pure helper without facts, and a changed plan in any module.
Bodies without source facts have, as in a module without literals, no comparison
with the source text; the program validates them as they are. The regressions are
in `tests/project/static_text_returns.rs`.

## Public API and command

```rust
pub fn snapshot(
    root: &std::path::Path,
    entry_module: &str,
) -> Result<WorkspaceSemanticGraph, Vec<Diagnostic>>
```

The public immutable types are exactly:

```text
WorkspaceSemanticGraph
WorkspaceSemanticGraphEntry
WorkspaceSemanticGraphModule
WorkspaceSemanticGraphDeclaration
WorkspaceSemanticGraphEdge
WorkspaceSemanticGraphLimits
WorkspaceSemanticGraphBudget
```

No fields or constructors are public. The graph exposes borrowed string
getters for schema, manifest schema, revision, digest, entry, modules,
declarations, edges, nonclaims, and canonical JSON. `limits()` and `budget()`
return their public `Clone + Copy + Debug + Eq + PartialEq` value types.
Modules expose path, module, source schema/revision/digest, dependency depth,
and permits. Declarations expose ID, wire kind, wire identity origin, and
nullable owner/path/module. Edges expose their ten wire fields. `to_json()`
borrows the exact compact JSON body.

```text
semaprax workspace-graph <root> <entry-module>
```

The API JSON has no terminal LF. CLI success writes the API JSON followed by
exactly one LF. Wrong arity exits 2 with
`workspace-graph requires exactly <root> <entry-module>` and no stdout.

## Entry and authenticated closure

`entry_module` is exact ASCII
`[A-Za-z_][A-Za-z0-9_]*(\.[A-Za-z_][A-Za-z0-9_]*)*`, is not normalized, is at
most 16,777,216 bytes, and must equal one authenticated module. It need not
define `main`. Malformed entry text is `SPX-G170`; an absent canonical module
is `SPX-G172`. The length check precedes grammar and never echoes an oversized
entry.

All 2–32 managed modules are parsed, resolved, cross-file checked, and bounded
before projection. Modules sort by UTF-8 path bytes; permits retain source
order. Declarations sort by stable ID and contain closure-owned source
declarations plus the compiler prelude exactly once. Compiler-owned prelude
declarations have null path/module. Synthetic declarations and stubs are never
emitted. Edges retain only closure-owned emitted facts and use the exact
Workspace edge tuple order.

Independent per-module Vec selection follows exact authored imported function
signatures and imported record/variant field paths, including nested type aliases.
Unrelated provider declarations or bodies, missing persistent IDs, wrong modules
and retained HIR metadata do not select Vec. The source-only cursor uses 514 fixed
pending/visited slots, 4,096 visited fields and 1,000,000 work units; its full
backing is charged before use. Exhaustion supplies no declaration authority.
This selection reconciles the compiler-owned inventory and admits no new type.

An import whose identity its provider no longer declares is refused with
`SPX-G172` at its `use` line, even when checking another import first fails on
it. The help suggests a declared identity of the same kind only when exactly one
is close to the missing spelling; no source is repaired.

## Canonical wire

The schema is `semaprax.workspace-semantic-graph.v1`; the manifest schema is
`semaprax.workspace-semantic-manifest.v1`. JSON is compact canonical UTF-8 with
no BOM, whitespace, CRLF, or terminal LF. Top-level key order is:

```text
schema,workspace_manifest_schema,workspace_revision,graph_digest,entry,
modules,declarations,edges,limits,budget,nonclaims
```

Nested key order is:

```text
entry:       module,path
module:      path,module,source_graph_schema,source_revision,source_digest,
             dependency_depth,permits
declaration: id,kind,identity_origin,owner,path,module
edge:        caller_path,caller,target_path,target,kind,site,expression,
             ast_path,alias,ordinal
```

Declaration kinds are `resource`, `resource_drop`, `record`, `field`,
`variant`, `variant_case`, `case_field`, `interface`, `import`, and `function`.
Identity origins are `explicit`, `automatic`, and `compiler_owned`. Edge kinds
are `call`, `capability_authority`, `effect_requirement`, `function_import`,
`type_import`, and `type_reference`. Sites are `module`, `type`, `requires`,
`body`, and `ensures`. `alias` is an empty string when absent, never null;
nullable declaration owner/path/module values are explicit JSON null.

## Digest

`graph_digest` is lowercase `sha256:` plus 64 hex digits. Its domain is the
exact bytes `semaprax.workspace-semantic-graph.artifact-digest.v1\0`. The hash
input is:

```text
domain || u64_le(payload_byte_length) || payload
```

`payload` is the exact compact top object without `graph_digest`, but with the
final fixed-point `used_output_bytes`. A fixed-width digest placeholder sets
the final size. The implementation then hashes once, inserts the digest,
renders again, and checks the exact length and typed binding.

## Limits and budget

The `limits` object has this exact order and values:

| Key | Value |
| --- | ---: |
| `max_managed_files` | 32 |
| `max_reachable_modules` | 32 |
| `max_entry_module_bytes` | 16,777,216 |
| `max_total_source_bytes` | 16,777,216 |
| `max_declarations` | 4,096 |
| `max_callables` | 1,024 |
| `max_call_sites` | 65,536 |
| `max_uses` | 4,096 |
| `max_resolved_cross_file_edges` | 65,536 |
| `max_dependency_depth` | 16 |
| `max_builder_bytes` | 134,217,728 |
| `max_manifest_bytes` | 1,048,576 |
| `max_output_bytes` | 16,777,216 |
| `max_retained_generations` | 32 |
| `max_staging_attempts` | 32 |
| `max_unexpected_inventory_entries` | 0 |

Corrective byte compatibility: `max_builder_bytes` is 134,217,728 because that
is the `SPX-G171` enforcement limit (see "Builder ceiling and replay scratch
ledger" below for the raise from 67,108,864). Earlier v1 output that encoded
16,777,216 was defective and is not canonical. Re-rendering a graph with the
corrected limit changes its digest, but does not change the schema or raise a
ceiling.

The `budget` object uses the corresponding `used_` names in the same order.
Full authenticated-work counters are `used_managed_files`,
`used_total_source_bytes`, `used_declarations`, `used_callables`,
`used_call_sites`, `used_uses`, `used_resolved_cross_file_edges`,
`used_dependency_depth`, `used_builder_bytes`, and `used_manifest_bytes`.
`used_entry_module_bytes` is the submitted entry scalar;
`used_reachable_modules` is the emitted provider closure;
`used_output_bytes` is the complete no-LF artifact; and
`used_retained_generations`, `used_staging_attempts`, and
`used_unexpected_inventory_entries` are authenticated storage state.
`used_builder_bytes` is the maximum sequential builder-phase debit:
`max(canonical_phase_bytes, core_phase_consumed_bytes)`.

The core phase charges a resolver pre-bound before it links anything, so a
program that cannot fit is refused with `SPX-G171` before mutation. The
pre-bound is computed from the authored program alone and is deliberately an
upper estimate, composed of three terms: structural source bytes (the AST
node footprints) times 24, which covers the sixteen footprints the
compile-time bundle assertions establish plus eight for map and tree
bookkeeping; string-content bytes times 64, the at-most 48 retained copies of
a source string plus bookkeeping; and, for every declaration identity slot a
resolved expression of that shape can hold, the longest identity in scope
times 16. A scalar expression holds three slots, a call or construction four,
a variant construction five, and `Try` eight. Before the split, every source
byte and every expression were charged at the `Try` and string rates, and a
4.9 KiB module of twenty scalar functions exhausted the budget.

The pre-bound can reject a build before linking, but it is not the only check.
Both the estimate and the structures actually retained by the core build are
reserved against the same `builder_bytes` budget. Either overflow produces
`SPX-G171`. A looser estimate rejects earlier and a tighter one later; neither
removes the retained-memory bound.

Independent edge replay compares the complete current source/HIR occurrence,
type-reference, effect and capability projections directly. It does not allocate
a second text rendering of those edges and discard it. Real replay scratch keeps
the sticky `workspace edge proof` reservation stage; removing the unused text
carrier neither refunds preceding reservations nor changes edge/output limits.
Owning executable qualification of this reduction is pending.

Authored expression-site reconstruction reuses one UTF-8 path buffer per root.
Its inline carrier and each complete replacement backing are charged before
allocation, including overlap with the previous backing; child return truncates
the buffer without refunding the cumulative debit. Callback path bytes, order,
lowered traversal suffixes, and separately charged owned edge copies stay exact.
This changes scratch construction, not parsed depth/call quotas or authority.

A final live resolved-core budget refusal may include additive help with the
first sticky reservation's requested bytes, remaining bytes, and reserved
floor, captured from that exact attempt before its budget is restored. Optional
floor refusals remain non-sticky and are not recorded. Failed earlier retries
and nested child phases cannot supply the final attempt's evidence. A scoped,
compiler-owned internal stage may identify the enclosing prebound, synthetic
module construction, cached HIR validation, fresh HIR resolution, or resolved
module retention operation. An unlabelled reservation reports stage `unknown`;
the stage never comes from source and does not identify the exact inner call.
Once required work has selected a refusal, later required requests, including
zero-sized authentication, remain refused without spending the balance.
Positive optional writes may still consume already reserved error-trailer
space; neither those writes nor clearing a trailer floor clears the refusal or
restores required-work admission.
Resolved-core construction provides an enclosing fallback label; compact
validation inventory, uncached synthetic AST peak reservations, authored module
signature validation, frontend lookup/resolution/retention and imported Vec
instance inventory have narrower operation labels. These labels neither alter
the cumulative ledger nor attribute a prior unlabelled refusal retrospectively.
Canonical shared-loan storage preparation installs its enclosing production
stage before capturing the existing CFG reservation owner. This fixed label
covers the preparation scope, including owner acquisition, plan rebuilding,
append and sealing; it does not identify a particular inner request. The same
budget, numeric first-sticky receipt, quota/work, restoration and paid help
omission rules remain authoritative. Test-only operation traces are not
production attribution, and the exact inner operation remains unknown.
The same budget also captures the compiler-owned Rust caller location of its
first sticky reservation. This stores one static reference without allocation
or backtrace collection. The final attempt captures it before restoration,
separately from the unchanged numeric receipt. Outward help may append its
file, line and column; an active report budget retains the earlier omission
behavior. A caller may be a shared payment bridge, so this location does not
by itself identify the semantic operation. It grants no source or payer
authority and never changes a debit, stage, refusal, limit or successful graph.

These quantities describe the cumulative reservation ledger, not a retained
peak forecast, allocator measurement, or process RSS. The SPX-G171 code,
message, source immutability, and ceiling are unchanged. Missing evidence is
reported as unknown, never synthesized from the static forecast.

At the default 134,217,728-byte builder limit, an exhausted primary formatter
borrows the complete fixed message ``Workspace Semantic Graph `builder_bytes` exceeds 134217728``. It retains the formatter's original debit
and first sticky refusal without allocating message backing. Diagnostic cost
controls reproduce the refused reservation before measuring its output.

### Builder ceiling and replay scratch ledger

Independent cleanup replay is verification scratch: every carrier it reserves
is released when the program's replay returns and none is retained by the
resolved program, graph or artifact. Since the ordinary replay payer was
separated from admission, those per-allocation charges were settled
cumulatively into the builder ledger, so one program's replay of its members
was charged as if every member's freed scratch were still live. Replay now
keeps the same `ActiveBuilder` payer and every charge, but debits a detached
per-program ledger of `MAX_REPLAY_SCRATCH_BYTES`
(`src/cleanup_plan/validate/scratch_ledger.rs`). That ledger is never settled
into or refunded to the builder ledger and is independent of the enclosing
ledger's remaining or nested limit; its exhaustion is the existing `SPX-H006`
replay refusal. Without an active ledger replay stays unobserved; an already
refused builder keeps its route.

Replay charges are cumulative allocation requests, not live bytes: freed
carriers inside one member stay debited. Measured whole-program replay debits
are 53.9 MB for `std/pattern` (128.5 MB in a test build), about 150 MB for
ShiftSim's `shiftsim.schedule.run`, about 322 MB for the nested String-vector
response consumer, and 3,635,613,686 bytes for the unfactored ShiftSim
schedule, all of which completed with normal process memory. A byte ceiling
on such a counter is not a memory bound; the replay remains bounded by
`MAX_REPLAY_WORK_UNITS`. `MAX_REPLAY_SCRATCH_BYTES` is therefore 4,294,967,296
on 64-bit hosts, above the largest measured admitted program, and refuses only
a runaway counter. Releasing freed carriers would let it fall to a real
peak-scratch bound and would also remove the allocation churn.

Even without replay scratch, the cumulative builder debit of the bundled
standard-library and application closures exceeds 67,108,864 bytes:
`std/pattern` 79.1 MB, `catalog-normalizer` 76.0 MB and the Catalog
scoped-record successor 81.8 MB in their tightest fallback-mode attempts (the
successor still overflowed every mode at 83,886,080 bytes), and the ShiftSim
typed-record application, the `semaprax new` typed starter, refuses at
100,663,296 bytes and completes at 134,217,728 bytes after a 133,282,152-byte
debit, earlier attempts' debit retained across fallback retries.
`MAX_BUILDER_BYTES` is therefore 134,217,728; the ShiftSim margin is under
1%, so the next growth in that closure needs its own measurement. The limit is
a cumulative reservation bound, not a retained-memory or RSS forecast.

The legacy estimate uses the longest authored identity in the whole workspace.
If that estimate would exceed the builder limit, an additive fallback repeats
the same arithmetic with each module's own transitive dependency closure and
the frozen prelude as its identity scope. Reverse-dependent test declarations
cannot occur in that module's synthetic HIR and therefore cannot enlarge its
identity bound. Every previously accepted estimate is retained exactly; the
fallback runs only after a builder-limit refusal. Structural and string factors,
the builder limit, and actual allocation charges remain unchanged.

If both estimates refuse, a third attempt accounts inline AST storage once:
embedded String headers, and the audited inline expression and pattern fields,
are already included in their enclosing values. Every separately visited
expression keeps its complete raw footprint. Primitive literal roots omit
only the fixed owned storage-slot, flag, place, and plan-slot structures that
their Value ownership and literal lowering never create; their state,
transition, and control-flow metadata and all bookkeeping remain charged.
Compile-time bundle assertions preserve the remaining fixed HIR bound.
String-literal and assignment-field payloads and nested declared/function types are explicitly
charged. Primitive literals and checked scalar unary/binary roots retain their
expression identity but need neither a nominal result-type identity nor an
owned cleanup temporary; their operands remain independently charged. This
also applies to scalar-valued blocks and uniform scalar control-flow results.
Ordinary nongeneric calls use their exact authored local/imported return type,
or the frozen byte-operation signature, to establish the same two absent
slots; expression and callee identities remain charged. Unknown, generic,
nominal, and potentially shadowed calls retain their conservative charges.
Unshadowed primitive value parameters and uniquely declared scalar locals omit
one unused nominal-type slot per read, retaining both the expression identity
and the binding identity of the resulting Place. Local facts begin only after
their initializer and end with their declaring block; duplicate, pattern, loop,
and closure bindings remain conservative. Assignments cannot establish a fact,
and native import precedence remains unchanged. All other identity slots and every expansion factor stay unchanged. Standalone
strings, synthetic runtime structures, generic-instance estimates, and transient
imported bodies retain their prior charges. Successful receipts from either
earlier attempt remain byte-for-byte unchanged.

If the raw-AST estimate also refuses, the final fallback sums retained
synthetic AST/HIR costs across modules and retains the historical charge for
one maximum transient full-function import clone across the sequential module
loop. This remains a conservative estimate after signature-only stub creation;
completed ordinary imports have zero-capacity contract vectors. Earlier
accepted estimates and receipts remain unchanged.

If that sequential-peak estimate also refuses, one further fallback omits
that historical transient-body peak. Ordinary imported stubs now clone only
their signature: their provider bodies and contracts are never allocated in
the consumer. Checked compiler wrappers still retain their full implementations
and their existing runtime charges. The new fallback keeps all retained
structure, string, identity, and runtime costs, and the same builder limit;
earlier successful receipts remain unchanged.

The final output-carrier profile reserves the complete compile-time asserted
expression HIR/cleanup bundle directly, retaining all eight bookkeeping
footprints. Its audited single-root resolver branches retain one identity
heap carrier; default bodies, generic expansions and traversal synthesis keep
their independent ceilings. Other profiles retain their historical receipts.
Independent call replay borrows the final core's immutable edges, reconstructs
all ten fields from authenticated AST occurrences, rejects missing, extra and
duplicate occurrences, then checks retained HIR and capability projections.
Every allocation still consumes the live ledger; the builder cap is unchanged.

The authored ordinary-call absence proof applies only to the final exact
profiles' already carrier-free boxed/argument-vector positions outside closures.
It authenticates unique local or imported monomorphic function headers and
excludes every spelling bound anywhere in the owner, native imports, compiler
operations and generic owners/targets. Incomplete bounded name/traversal scratch
keeps the historical carrier charge. Only six auxiliary carrier footprints are
omitted per qualified root per retained HIR copy; all four cleanup-storage
footprints, the complete expression, children, identities, strings, plans and
bookkeeping remain charged. A separate typed proof invoice is added once to
each participating module forecast, including zero-qualified and failed proofs;
it receives no AST/HIR expansion multiplier or semantic-cache copy factor.
For modules with 64–512 participating raw headers, the proof uses a bounded
sorted multiset of borrowed interface, local-function and enabled-import
headers, with one invocation-local last-position hint. The hint selects only a
raw row; it retains no admission verdict. Every selected query rechecks the
original compiler-operation, multiplicity, import kind, provider/module/ID,
generic and arity predicates. Duplicate spellings remain separate rows. Its
array capacities, initialization, sorting, selector, receiving slots and
queries all enter the module proof invoice; small and oversized modules retain
the complete linear scan plus the selector invoice. Cold and sparse programs
can therefore cost more. Whole immediate-linear and pre-proof forecasts remain
independent controls; application fit and net savings require current execution.
Source and regression definitions await executable qualification (#898).

For the modular local-call proof, a session with at least eight aliases can
remember the first complete unsuccessful alias scan (#3344). Each spelling
sets a bit from its first byte and length. A clear bit rules out a match.
A set bit requires the original scan, even for known collisions. A partial
scan publishes nothing. All probes and construction pay for their work and
storage. A negative probe still debits the full prior logical comparison work
from the sum of alias lengths, the count and the query length. Two words
formerly holding arities hold the mask and sum. Arity comes from the same
authenticated immutable function. Cold and collision-heavy cases can cost more.

A modular session may also hold a one-based provider position after a
successful identity comparison (#3349). Zero requires a fresh scan, including
when a position does not fit in one byte. Reuse requires the same program,
authored index and program slice. It checks the selected program by pointer,
retains the original logical visit count and repeats the function-specific
kind, identity, module, path and pointer checks. Setup and each probe are
charged even when the provider is early or absent.

In the final uncached mode 6 pair only, the resolver places ordinary
preconditions and postconditions directly in expression vectors and the body
directly in the function. Each authenticated local literal, unary, binary,
conditional, variable or block root in those positions can omit the same six
auxiliary carriers once in each estimate (#3302). Children keep their own
positions. Calls earn no new credit. The exact module and function witnesses
must belong to the current source, with an explicit identity and distinct
source spans. Incomplete walks, generics, methods, closures, invariant
re-resolution, annexes and synthetic bodies keep their allowances.
The existing identity scratch account prepays 512 bytes per participating
arm, inspected local type, completed owner selector and attempted direct
root, including misses. All earlier receipts, expression and function
storage, bookkeeping, cleanup, loan and live builder charges remain.
A smaller bound alone establishes neither application admission nor a
physical allocation reduction.

For the same direct owners with a nonempty source span and an authored
block body (#3339), each final arm can also use the exact function header
bound. The source header excludes its separately billed body and return
type. Of its sixteen fixed footprints, keep at least the complete
`HIR_FUNCTION_FIXED_BUNDLE` plus one declaration. If these leave no
surplus, keep the old price. The additional span and kind checks and
arithmetic cost one `HEADER_STEP` before inspecting the candidate. Keep
the eight bookkeeping footprints, raw source, child and identity charges,
imports, additional materializations and every live construction debit.

In the final mode-six pair only, a read of a unique, unshadowed primitive
value parameter in such an owner (#3386) can also omit the four owned
storage footprints at that variable. Binding lookup produces a non-owning
place. Neither the inventory nor the cleanup plan creates a temporary or
owned argument slot for it. Inline parents keep their carriers. The prior
scalar-identity census supplies the witness, with no second lookup or new
backing. Each arm prepays one fixed proof step (160 bytes on x64) per
candidate, including span misses. Require a nonempty name of at most 64
bytes other than `result`, with exactly that span width inside the root.
Keep the earlier prices for captures, methods, ambiguous bindings, views,
defaults and additional materializations. All loan, identity, call-epoch,
bookkeeping and actual construction charges remain independent.

In both arms of the final mode-six pair (#3398), charge the inventory
and plan entry-state headers once in the function bundle. Each is inline
in its parent and contains two vector headers. The raw expression count
includes one fixed bundle per visited expression, so exclude only these
duplicate headers (96 bytes per expression on x64). The scratch account
prepays one checked calculation per arm (232 bytes on x64), even for an
empty count or a miss. Keep live and conditional parameter payloads,
variant cases, flags, places, slots, transitions, blocks, edges, regions,
loans, bookkeeping and live debits. Runtime and generic expansions, cached
forecasts and earlier modes retain their prior calculation. This changes
the forecast alone and establishes no application admission.

For the same direct function headers as #3339, both final mode-six arms
can also bound a prefix of plain local statements (#3428). The block must
have at most 32 statements and the owner at most 16 parameters. Stop at
an unsupported statement. Require distinct, ordered spans with canonical
spacing around the binding name, at most 64 name bytes, no parameter
collision and an unannotated authored declaration. An assignment must
target one earlier mutable local in that prefix, with no field. A duplicate
declaration of a selected name cancels the prefix allowance.

Only the sixteen fixed copies of the statement header outside its inline
expression are eligible. Retain at least a complete resolved statement,
two additional resolved bindings and a scope key, or the old price if
lower. The eight bookkeeping copies, child expressions, text, identities,
cleanup, loans and live charges remain intact. Each arm prepays 272 bytes
on x64 per eligible block and 512 per attempted statement including
misses. These are forecast scratch costs. The bound establishes no
application admission or reduction in physical allocations.

[Prelude forecast accounting v1](WORKSPACE-GRAPH-PRELUDE-FORECAST-V1.md)
corrects the missing unconditional Option/Result retained-declaration term in
all private forecast modes. For that term only it supersedes the historical
fitting-receipt preservation clauses above and below. The complete original
forecaster and receipts remain historical controls; graph schemas, quotas,
expression discounts and live allocation charges are unchanged. Qualification
of the source correction is pending.

A present frontend has a separate mode-seven exact fallback after every older
fitting receipt has been considered. It sums the synthetic AST and runtime cost
of every module; it never selects the mode-five sequential peak or mode-six
filtered output lifetime. A parsed-only frontend retains one complete HIR bundle.
A semantic frontend stages a checked-cache HIR clone while core construction
retains the original, so this forecast charges two complete expression/cleanup
bundles. The original eight bookkeeping footprints remain charged once;
only the fixed HIR expression/cleanup bundle is doubled. Shared ExpressionId
Arc backing is charged by actual constructor occurrence, not twice merely for
a clone. Other string-copy, declaration, generic/default/import and identity
ceilings remain charged. The same live builder ledger and checked-module cache
limit still apply; an exact forecast is not evidence of physical allocation or
of an application fitting the unchanged limits.

Only an uncached core may use this final sequential-AST peak. The builder
receipt begins after the authored source programs have been parsed and retained,
and covers the core's synthetic AST/HIR construction; it does not re-charge
those pre-existing authored ASTs. Each synthetic AST, including its generated
default-expression bodies, is live only while its own HIR resolves. On the
final output-carrier fallback, that HIR yields exact declaration facts plus
function/type signatures (including generic parameters, effects, and checked
Vec/Box wrapper identity), then drops before the next module resolves; only
the filtered `WorkspaceResolvedModule` and those compact facts remain. The
mode-six receipt charges the accumulated filtered output and compact evidence
beside one current full synthetic AST/HIR, rather than summing full HIR for
every completed module. The cross-module checks compare that extracted evidence exactly.
For a retained local declaration the validator compares kind, origin, owner,
path and module against the immutable expected row while the HIR is live
(#3345). It pays for a borrowed lookup, map slots and an owned key, and
retains a comparison bit with the key. Duplicates still fail immediately.
After extraction the first differing actual key precedes the first missing
key in diagnostic order. Only the complete expected map is returned.
Compiler-owned prelude declarations are compared separately against the
independently selected module prelude (#3348). Their actual IDs and rows are
borrowed only while the module is live. Traversal, map slots and ordered
comparison including termination are charged. Visiting every declaration
can cost more on wide modules with few compiler rows.

A semantic frontend stages both synthetic AST and HIR in its checked-module cache, so it
stops at the earlier summed receipts and never selects this final fallback.

The final output-carrier profile charges each compact signature heap clone and
declaration map entry before allocation. Synthetic AST clones receive a
monotonic maximum-peak reservation; the remaining HIR forecast is still
reserved before resolution. Forecasting excludes imports for the retained
local output without cloning an authored Program. A fixed-size index orders
modules by descending full-minus-retained HIR overhead, with a path tie-break;
the forecast and resolver use the same order. Completed outputs are restored
to canonical path order before validation and publication.

On the live uncached import route only, [#3388](https://github.com/wavect/semaprax/issues/3388)
excludes the caller's borrowed expression slots from this synthetic AST peak.
The existing raw census adds one `size_of::<Expr>()` for each expression
visited by `ast_expr_cost_at`. Inline parents already exclude that slot.
Capture the count immediately after the authored program, before any private
layout, stub, wrapper or default. The checked product leaves all strings,
other payloads, generated declarations and the input carrier charged. The
full census still completes, including its limit checks. No static forecast,
resolution, validation or cache charge changes.

The original import verifier and immutable authored map bind every target.
The live proof additionally rejects duplicate IDs or aliases, protocol imports,
Vec/Box wrapper candidates, detached callers, any source with a record invariant
and inventories above 32 imports or 64 modules. A successful ordinary census
has indexed every one of those imports, so the subsequent typed constructor
selects the borrowed view. Other inputs retain the prior peak calculation.
The ledger pays the proof on misses too and charges only positive increases
in the watermark. Check sticky refusal even when there is no increase. Small
modules can cost more. The `uncached_peak::borrowed::tests` controls compare
the same physical constructor and resolution through release on both sides.
Any reduction is in the reservation for a copy already absent from this path.

For the same mode-six route, [record descriptor forecasts](DESCRIPTOR-FORECAST-V1.md)
can charge a smaller text buffer for a literal sort, uniqueness check or
field update on a source-authenticated flat record. This changes only the
HIR text estimate. Unproved layouts keep their maximum charge. Construction
and replay still validate and pay for their actual inputs.

For this final mode only, the completed-module retained forecast may distinguish
constructor-covered reachability scratch from retained output. A separately
counted, constructor-complete function census may remove only the existing typed
reachability/point-queue allowance (74 bytes per expression on the admitted
profile) from that function's retained term. The full construction allowance,
fixed function allowance, and every live allocation reservation remain charged.
Coverage follows authenticated scalar constructors, statement/contract roots and
monomorphic local call signatures, including the actual AST-to-HIR/CFG point
association; it is not selected by declaration names. Generic/default/synthetic
expansions, unknown constructors or targets, and an incomplete function census
retain the complete old expression tariff for that function. Census, association,
iterator, receiving and retained bookkeeping roles are paid before use, with
checked arithmetic and the complete old forecast retained independently.

The source-census local-name directory may use a negative byte-length residue
filter in the unused high bits of its existing count word. Its low eight bits
retain the exact 0..128 entry count; all original directory backing remains
charged. The residue width follows the actual usize width, with shifts strictly
below that width. A missing bit omits the real array/Option/string-comparison
producer; a collision still executes the complete exact spelling scan. The
filter never establishes equality or a checked callee, and it does not depend
on module/function names. Insert and query scalar/length/index controls are
charged before formation. The original method bodies remain independently
executable at the same ABI with the same directory layout and original fee
model. Existing cold-invoice controls retain that explicit old mode; current
whole-census controls separately include the new controls and honest hit-only
or tiny regressions. No already-completed tariff or retained HIR allowance is
subtracted because a census frame has dropped. Application admission still
requires the original production-cap owner.

Later cross-module validation is a separate live window: all completed module
outputs remain live while one function is validated. Its bound includes the sum
of retained outputs and compact inventories, the maximum simultaneous covered
function reachability/point-queue scratch, and the separately counted growing
canonical function directory, loan-storage headers and receiving costs. It does
not substitute a retained-only measurement for the whole construction or later
validation peak. The original module ordering and path ties remain unchanged.
A refusal selected by this later window is attributed to that window, rather
than to a last-module construction step; sticky error selection and full
teardown still apply. This distinction does not establish a numerical saving or
application admission without the owning allocation, fallback and application
gates.

Exact authored declaration collections now lend a sealed compiler-only
`ProgramSource`; local presentations own only an optional scalar `main`.
A concrete presentation identity distinguishes overlays of the same source.
Imported presentations borrow the authored slices and own explicit aliases,
independently derived private layouts, rewritten signatures/checking defaults,
and a missing scalar main. Ordinary Vec/Box wrapper classifiers retain the same
complete imported body, including generic materialization. Class methods keep
the same exact copied imported declaration. Every ordinary import, ownership,
byte-helper, source, prelude and declaration-index check still runs.

The uncached ordinary-import producer may instead retain a closed scalar
signature view: nongeneric value-mode primitive or standalone `string`
parameters and results, with no reserved `std.` identity or yielding/session
clause. Invariant, Agent and protocol-sensitive presentations retain the complete owning fallback.
The view lends the provider's exact signature metadata and uses the original
finite zero/default expression (including the exact empty-string literal),
empty checking contracts and no continuation clause. It carries no checked authority. Source and HIR validation still visit
all effective functions; expression identities remain function-scoped even when
two views share a finite default's immutable AST address. Only presence scans
whose finite-default contribution is false use the separate same-width profile
projection. Constructor/provider checks are prepaid before view formation;
there is no per-pass presentation allocation or credit against existing fees.
The shared empty-string AST has zero buffer capacity and is process-static;
each resolved expression still receives its own function-scoped identity.
Owned/borrowed string parameter modes and aggregate defaults stay owning.
Broader ordinary imported signatures retain the original owning producer.

Generated directories and the complete borrowed type-name index are paid before
allocation. Recursive generated roots retain the existing iterative `Program`
teardown owner on success, construction errors and refusal. Before roots are
copied, the producer pays each teardown worklist's minimum backing and a
fourfold undiscounted inline AST census, covering cumulative geometric worklist
requests; this is real new teardown allowance, with no cap increase or forecast
refund. Plain scalar/default overlays keep their allocation-free teardown.
The saved standalone cache-key receiver pays both replacement directories
while recursive roots remain under their owner. The independent receiving
comparison acquires each real combined directory at its original
construction frontier: types before copying types, functions only after the
complete type-name verdict. It pays the affine owner and requested backing
before `try_reserve_exact`, settles any actual excess capacity before refusal,
and keeps only generated declarations in the borrowed view's logical length.
The structurally affine owner contains the actual Vec and immutable authored
slice plus the current payer. It lends element slices and bounded push only,
never a mutable Vec or detachable pointer ticket. Allocator address reuse cannot
transplant backing authority; this is ownership, not admission authority.
The receiving comparison validates both owners and sticky state before cloning
payloads, appends authored roots into the paid spare backing, then rotates to
canonical authored-before-generated order and moves the same Vec once.
Original raw payload forecasts, counters and caps remain unchanged. Ordinary
and warm import construction retain additional spare capacity/control storage;
cold retention avoids a second overlapping directory allocation. This is an
explicit storage tradeoff, not an established efficiency or fit improvement.
AST-only frontend passes receive resolved HIR without constructing a discarded
cache key; original counters and the explicit legacy owning receiver remain.
The current checked cache publishes an immutable parsed-source owner and a
separate generated overlay for eligible borrowed keys. The original
resolved-core ledger pays the source ownership headers, retained ordinal
storage and parsed-owner directory before acquisition. The key stays pending
through dependency restoration and binds to the actual current source slot
before publication. The graph uses the maximum of the actual sequential
builder-phase debits. See the [checked cache contract](PROJECT-SEMANTIC-CACHE-V1.md#first-checked-cold-source-view).

Owning controls retain all original standalone and raw-graph gates.
`key_directory::tests` covers real zero/exact/short/sticky allocation/Drop,
source/detached-owner refusal, bounded no-growth mutation and terminal transfer; `borrowed_imports::tests::full::receiving`
covers complete old/current projections and full constructor/retention/Drop
costs separately. The [source-split receipts](evidence/immutable-cache-source-split/HANDOFF.md)
record the active cache path's cold and warm parity checks.

One actual resolved-core invocation may retain byte-helper proof Vec/cursor
backing across its sequential forecast and constructor phases. Reuse is bound
to the exact immutable program slice, authored map and captured live budget Rc,
with sticky required-zero checks before clearing or lending storage. Each new
logical phase clears all memo verdicts and cursor frames and repeats the full
original source/provider/body proof and original per-phase work allowance.
Failed or incomplete scopes poison the owner; ordinary Drop returns storage
without restoring allowance or replacing the first refusal. Additional owner
and simultaneous phase controls are prepaid, and growth still pays the full
original replacement acquisition. Pre-core/standalone proofs and every new
resolved-core attempt stay independent. Original forecasts, HIR bounds and
caps remain unchanged. The complete old receivers and focused physical/Drop
controls require executable qualification; this is no application-fit claim.

Record invariants run ordinary source verification first, then the same clause
inventory and desugaring passes. Writable AST is copied at those genuine
transformation boundaries; lookup no longer needs an owning synthesis copy.
The original owning transformation functions and full synthetic producer remain
independent saved oracles. Authored pointers, alias/default bytes, complete
canonical/graph/HIR diagnostics, real directory replacement layouts, and
constructor/resolver/cache-publication/Drop lifetimes have source-authored
owners, including generic wrappers, class methods and invariant negatives.
These owners are unexecuted at authoring time. No full #776 release qualification,
application-fit, reduced HIR forecast, or performance result is claimed here.
All original application inputs, fuel, caps and profile admission remain fixed.

Within one resolved-core validation attempt, private type authority retains one
borrowed owner bound to the exact immutable Program slice and authored map.
Its lazy complete top-level proof is charged to the first caller's existing
work allowance; callers retain their original independent work/depth ceilings
for import, root, contains and current-HIR signature checks. The owner reuses
one precharged DFS frame allocation and, where class methods require the old
lookup universe, one precharged legacy function/type map. Roots remain logically fresh per caller. The current receiver retains one
invocation-paid full-census roots Vec beside the held DFS backing. Each exact
Program/map/caller/ledger-bound exclusive lease clears and rebuilds all roots,
repeats the original traversal and per-caller WORK debits, and checks current
HIR through fresh contains/signature queries. A Drop guard holds both mutable
borrows through each complete declaration/signature consumer, then clears roots
and DFS frames on success, error or unwind. Incomplete traversal poisons the
owner; ordinary semantic mismatches retain their original non-poisoning meaning.
Only replacement roots backing that is no longer acquired loses its debit;
there is no refund, smaller census, authority/result cache or cap adjustment.
New invocation/lease/enum/RefMut/Result/query/layout and callback carriers are
explicitly funded before formation, including the widened ordinary fallback
receiver. Empty or single-use cases have added controls without a backing
saving, and retained backing can increase overlap with later HIR. Full original
owning derivation, its sixteen-acquisition assertions, all four previous
consumers and prior core callers remain independently executable test controls. Every caller
and map binding is checked again, failed acquisition/traversal is sticky, and
scratch frames are cleared on failure. No source or HIR verdict, allocation
credit or mutable cache survives the attempt. Source-only controls require
saved-old roots/verdicts, exact and one-short repeated backing through Drop;
application recovery and performance remain subject to execution.

At the production default builder limit, an unnested core phase that exceeds
its budget after accepting an earlier estimate may retry with the raw-AST
estimate, then with the final transient-peak estimate, only when each is
strictly tighter. The final output-carrier profile is a different retention
strategy and may be selected without that numeric comparison; its complete
charges must still fit the unchanged cap. The failed partial core is dropped and private frontend
attempt state is rolled back before each retry. The recorded sequential-phase
debit is the maximum of all attempts; no enclosing budget is reset or refunded.
Explicit smaller-limit invocations and nested budgets retain their original
core-refusal behavior, and a successful earlier attempt retains its receipt.

The resolver allocates the ordinary-function carrier at the exact count of
nongeneric source functions and class methods. In final uncached retention, a
fully selected carrier with capacity equal to that count moves directly into
the retained module. Resolution already covers that physical allocation; no
second output allocation or output-carrier charge is invented. Nonempty loan
sidecars still receive their full charge. Partial selections and carriers with
spare capacity keep the existing compact-copy path and its complete reservation,
and earlier attempts retain their established receipts. No source prebound,
capacity factor or retained-closure forecast is reduced.

In that final uncached retention attempt, the sharing census starts with
distinct loan-plan identity backing keys. An allocation-free comparison census
counts the exact distinct candidates before reserving either carrier. It sorts
those candidates, then walks
and validates every retained HIR identity and marks only exact backing-key
matches. The final uncached census reuses these same carriers to visit every
proof backing: state 1 records HIR sharing, state 0 identifies independent
storage and state 2 records its complete physical debit once. Every proof key
must occur in the sorted candidate inventory, and every backing is validated.
The independent debit includes the full String capacity and Arc carrier; equal
text never establishes sharing. Only state 1 keys survive the final compaction.
This eliminates the second unmatched-reference vector in this final attempt.
Earlier attempts and standalone capacity APIs retain their original reference
inventory and exact reservations. Unreferenced HIR identities consume no entry.

One key vector and one byte-per-candidate match vector are reused across
functions and modules. Before consuming a module, both carriers reserve the
largest selected ordinary-function candidate census once, avoiding intermediate
replacement allocations. Before consuming selected generic instances, this
attempt also reserves the largest selected instance census once; authored
templates and exactly authenticated imported Vec/Box wrappers use the same
selector for census and retention. Unselected instances grant no census
authority. Earlier attempt receipts remain unchanged. Every replacement reserves both entire requested
capacities before allocation and charges any allocator capacity excess; earlier
allocations remain charged in the cumulative ledger. Both vectors are cleared
before each function, so a previous function's keys cannot exclude independent
or foreign proof storage. Missing HIR or proof backing refuses before scratch
allocation. The successor HIR walk retains the existing depth bound and uses
the existing one-million expression-work bound, rather than the 4096 loan
endpoint bound: HIR-only nodes are not loan points. The optional distinct-key
census uses a fixed 4096-bit stack bitmap to skip a prior-key scan only when
that bucket has never been set. Every bitmap hit, including collisions, uses
exact prior-key comparison; the bitmap grants no sharing or exclusion authority.
It allocates no heap storage and cannot change the distinct-key count. The
census still falls back after 64 million actual key comparisons. A refused
uncovered-proof reference inventory names the authenticated internal stage
`loan identity inventory`; this is the actual enclosing reservation operation,
not an inference from requested bytes or a change to the sticky refusal. Full-census fallbacks, proof carriers, unmatched
identities and earlier-attempt per-HIR-key receipts are unchanged. Reuse and
candidate intersection remove actual temporary storage; they do not discount
any allocation that still occurs or raise the builder limit. The full pattern
bundle and exact-limit/one-short hostile inventory gates remain required.

Cross-file edge reconstruction does not traverse an import-free module to
materialize paths whose output set is necessarily empty. Capability edges
are still emitted before that fast path, and the complete expected-versus-HIR
edge comparisons still reject missing, extra, or forged evidence. Type-site
replay borrows retained HIR expression identities; the authored projection
derives an identity lazily only when a type site needs it. Emitted identities,
paths, ordinals and canonical ordering are unchanged. The saved allocations
reduce actual builder work without changing any pre-charge or budget limit.

Canonical HIR identity validation compares the retained bytes directly with the
length-delimited expression/value identity encoding, without allocating a second
identity string solely for comparison. It checks every UTF-8 byte, execution
kind, owner, path and length delimiter, plus the value identity's cached hash.
The ordinary allocating encoder and the recursive validation reference remain
independent regression oracles. This removes actual temporary allocations and
their builder debit; it does not change any pre-bound, cap, canonical source
revision, identity spelling or source-graph JSON. Workspace/Project usage
receipts (and digests incorporating those receipts) may decrease accordingly.
Owned identity construction and all remaining allocations keep their existing
budget checks, including fail-closed overflow and nested parent debit.

The [shared-loan planner](SHARED-LOAN-PLAN-V1.md) uses bounded transient
forward-reachability rows and a fixed point queue. Its maximum 74 bytes per
expression (two points, each with four `u64` words, two `u16` links and one
membership byte) is included in `HIR_EXPR_FIXED_BUNDLE`; the boxed carriers
and queue indices are included in `HIR_FUNCTION_FIXED_BUNDLE`. Existing
compile-time assertions keep both bundles under the unchanged sixteen-footprint
fixed structural allowance. The forward table and queue do not survive a
canonical build or replay, and retained loan-plan capacity stays independently
charged only for nonempty own-root proof sidecars. This is an allocation bound,
not a measured change to the historical corpus or receipt values.

The identity factor was re-derived from measurement. A declaration identity at
one resolved occurrence is retained by the HIR node, the declaration, type and
call indexes, the validation sets, the cleanup inventory, the cleanup-plan
projection, and the retained edge set: eight structures, each able to hold it
as a map key and as a value, which also covers the transient resolver maps
live beside them. The previous factor of 64 additionally charged the copies
that the identity-slot count already enumerates, so every slot was billed for
the whole resolver twice. Measured with a counting global allocator around the
core build, lengthening every identity in a package by one byte raises the
heap that build retains by 0.87 to 1.11 bytes per identity slot — `std.test`
460 bytes over 416 slots, `std.core` 1,378 over 1,385, `std.bytes` 2,080 over
2,378, and `std.data.json.token` 2,409 over 2,755 — against 64 charged, so
sixteen keeps a margin above measurement wider than the structural factor's.
The structural and string factors were measured the same way and left alone:
adding a function to `std.core` charges 24 structural bytes per structural
source byte where the core build retains 3.8, and the string term is 1.2% to
2.5% of the estimate on the `std.data.json.*` packages. The tracked
`bounded_output` debit is not an under-count worth re-deriving against: it is
66% to 79% of the retained heap the allocator measures on the same builds.

## Authenticated local callee identity forecast

The uncached parsed-HIR mode may remove only a separately authenticated local
callee occurrence from the identity-text census. All remaining occurrences keep
`HIR_IDENTITY_COPY_FACTOR` unchanged. The certificate borrows the exact source
program, authored index, provider slice and original invoice; unrelated auxiliary
call-carrier roots grant no identity authority. Compiler/prelude calls, imports,
aliases, interfaces, generic/default/closure lowerings, shadowed function values
and unfamiliar expression shapes keep their original bounds.

The constructor map has eight families. These are constructor paths, not a claim
that every call physically creates eight copies:

| Family | Actual storage constructor and retained obligation |
| --- | --- |
| HIR call | `hir/resolve_expr.rs` clones the held `function_id`, then moves it through `Frame::FinishCall`; the callee's shared allocation key must match the declaration. |
| Declaration index | `hir/declaration_index.rs` clones the declaration ID into `functions_by_name`; the declaration entry and name lookup share the held backing. |
| Type index | The separate `types_by_name` namespace and retained resolved types do not create a function-callee entry. Nominal, case, field and type identities retain their complete allowance. |
| Persistent call index | `call_index.rs` clones the callee into sites, caller maps and target sets. Fresh expression-key Strings remain independently owned and charged. |
| Validation sets | `hir/validation/function_lookup.rs` either borrows the directory or clones IDs in its legacy map. Validation/checking work and temporary maps remain charged. |
| Cleanup inventory | `cleanup/inventory_builder.rs` traverses Call arguments without materializing callee text. Expression/storage identities and owned argument backing remain independent. |
| Cleanup plan | `cleanup_plan/build/finish_call.rs` clones the ID into `StatusProducer::PropagatedCall`; status-source expression IDs are fresh and retain their allowance. |
| Retained call edges | `hir/inspection.rs` clones IDs into the workspace call-edge set. Imported `WorkspaceEdge` paths remain independent Strings and receive no local certificate. |

The graph serializer's `BTreeSet<String>` is a ninth, different physical owner.
`graph.rs` inserts `callee.as_str().to_owned()` into that set. It is not a
`CappedString` output write and is never covered by this identity certificate.
`source_callables.rs` retains the complete mode-zero forecast before its HIR JSON
route; the final uncached retained WorkspaceModule route does not call that
serializer.

The owning constructor tests also retain the complete executable forecast from
`21574297e02afb6f286901171f6c179bf2ccea0a`, immediately before this certificate.
It uses the frozen two-word call proof and six-word result, rather than silently
repricing the old arm with the later constructor-retention fields. The original
whole source, its SHA-256 and a full UTF-8 inverse authenticate the namespace-only
compiled copy. The current carrier census's fee is observed independently, so
its later ABI/funding changes are explicit in the exact old/current equation.
All modes zero through seven, both retention policies and actual imported-source
inputs remain controlled. The complete immediately preceding mode-five uncached
sequential caller is also independently executable, with its same seven-argument
projection gateway and old result type. Its complete source and byte inverse
remain authenticated. Its old bound is compared with the actual current
mode-six caller including later composed corrections; that difference is not
exclusive attribution to the local-ID certificate. Existing matched-current
oracles stay enabled.

The added source is unqualified until the exact constructor, full-forecast,
proof-frontier and whole-caller Drop controls execute. Printed forecasts,
cumulative reservations and requested allocator layouts are separate quantities.
The local projection/HIR observation does not stand in for the final uncached
workspace caller, CLI49 or complete applications at their original caps. No
admission, positive net reduction, physical-device or RSS claim follows from the
source equations. Those existing application and production qualification gates
remain required.

An imported declaration is charged for what the synthetic projection retains,
not for the provider's source. A function import becomes a stub: the rewritten
signature, no preconditions or postconditions, and the return type's default
expression as the body. Its pre-bound is therefore the signature at the
resolved-structure rates plus that default expression, and the provider's
contract and body are charged once, in the module that declares them. Building
the stub clones one provider function transiently before replacing its body, so
the largest single imported contract is charged once per module in the earlier
estimates, or once across the sequential module loop in the final fallback,
at the raw AST rate with no structural expansion: no node of it becomes HIR. A type import is
retained in full and keeps its full charge. Before this split, every importing
module re-charged each imported body as resolved structure, so a conformance
module that imports every function its library exports cost a second complete
copy of that library — measured at 142,043 of the 226,999 raw pre-bound bytes
of `std.data.json.tests`, expanded by 24, which is why two packages of about
4.5 KiB could not be linked together. With that charge corrected, the budget
is spent on the whole package - library, examples, and conformance modules
plus any vendored `[dependencies]` source. Measured by padding the six JSON
packages with trivial `i64` helpers until `SPX-G171` fires, one package admits
between 19.7 KB and 22.1 KB of total source, varying with declaration and
expression structure rather than byte count alone. The same measurement before
the identity term was re-derived gave 12.3 KB to 14.2 KB.

Output is written through a hard sink before allocation. Exactly 16,777,216
bytes succeeds; one more reports `SPX-G171` for `output_bytes` with no partial
JSON. Typed render/digest disagreement is `SPX-G173`.

## Ordered nonclaims

The exact `nonclaims` array of the v1 schema is:

1. `no_exclusive_lock_stage_publish_apply_or_commit_authority`
2. `not_patch_evidence_signature_provenance_approval_or_reusable_authorization`
3. `not_general_formal_proof_or_behavioral_equivalence_certificate`
4. `no_target_codegen_artifact_project_test_or_external_execution`
5. `no_cross_file_impact_review_context_repair_or_patch_generation`
6. `no_cross_file_agent_context_embedding_or_search`
7. `no_generic_cross_file_composition`
8. `no_cross_file_resource_interface_ownership_borrowing_or_lifetime_composition`
9. `no_reexport_wildcard_implicit_or_ambiguous_imports`
10. `no_dynamic_linking_package_registry_network_or_dependency_fetch`
11. `no_raw_working_tree_git_editor_or_unmanaged_file_analysis`
12. `no_create_delete_move_or_flat_materialization`
13. `no_incremental_cache_persistence_or_repository_index`
14. `no_automatic_recovery_rollback_cleanup_or_gc`
15. `no_power_loss_network_nfs_or_overlay_guarantee`
16. `no_acl_xattr_ads_preservation`
17. `no_new_patch_source_graph_cleanup_backend_or_runtime_semantics`
18. `no_external_consumer_compatibility`

Item 8 describes what this graph authorises, not which imports the sources have; the
wording is corrected from Workspace v7 and Project v8 on, the schemas of a graph that
[imports a generic declaration](#imports-of-generic-declarations).

## Authority and evidence status

Snapshot holds one shared semantic-workspace lock while acquiring the
authenticated snapshot, performing the retained unified build, projecting and
rendering the graph, rechecking held objects and inventory, and performing a
checked unlock. No raw graph or authority escapes. The module exposes no
parser, verifier, source constructor, write, stage, `ACTIVE` pivot, backend, or
runtime authority.

Local canonical-wire, digest, mutation, cap, API/CLI, and preservation gates are
present. The internal literal whole-document fixture pins raw SHA-256
`sha256:6639d985e25d4d33a72e37034c6e3f116940d3598bbf46162a6baaeb547da972`;
the distinct public managed-workspace fixture pins raw SHA-256
`sha256:64dddc0c2046766640ec93b7a7249214d099f683a2b6f26f43cdc22073764a6c`.
Exact-head release evidence is HOSTED GREEN for v0.4.0; this document makes no status
promotion.

The additive Project-v7 linker admits one narrow exception to the former
value-only function boundary: a monomorphic imported function may accept exact
`borrow Slice<u8>` parameters only when its return is a non-borrowing scalar.
`Slice<u8>` is not globally added to signature-type admission, so borrowed or
owned byte returns, strings, arrays, named aggregates, resources, generics,
and other non-Value modes remain rejected. The one build that widens this is
the package-source workspace, which additionally admits a whole `own Bytes`
imported parameter under the same non-borrowing-scalar-result condition; see
[Multi-Package Source Capsule v1](OFFLINE-MULTI-PACKAGE-SOURCE-CAPSULE-V1.md).
That admission is scoped to that build and changes no Project, draft, or
candidate boundary. Linked HIR revalidates lexical
borrowing, exact symbolic root provenance, call closure, cycles, and capacity
before backend selection. This grants no persistence, mutation, lifetime
erasure, or general cross-file ownership composition.
The frozen Workspace Semantic Graph v1 `nonclaims` bytes above remain
unchanged: the Project-v7 linked-execution admission does not grant this
read-only carrier general borrowing or lifetime authority.

The internal owned-data source-call lane retains its existing authenticated
monomorphic record trees with owned Bytes and scalar leaves. It admits a
zero-argument or scalar-value factory, consuming record updates, and borrowed
record observers without selecting a public host descriptor. Every nominal
signature identity, including exposed nested records, must have an explicit
direct `use type` edge in the caller. Inference of a factory's result grants
no type-import authority. A refusal keeps `SPX-G172` and its original import
span; bounded help names the first missing nominal identity, provider module,
and exact type-import syntax from authenticated declaration metadata.

A monomorphic observer that borrows an owned byte record and takes no
`own` parameters may return a directly imported variant with scalar case
fields. Each field must be `i64`, `i32`, `u8`, `usize`, `char`, `f32`, `f64`
or `bool`. Empty cases are allowed alongside those payloads. Matching the
result copies the scalar values and leaves the caller's record available.
For example, [the process consumer](../std/process/src/tests.spx) matches
`Nonzero { code }` and then reads the same output's stream length.

The caller imports the variant by its exact persistent identity. A matching
name in another module grants no access. This rule excludes views, resources,
owned values, nested aggregates and generic payloads. The existing fieldless
result rule also accepts consuming calls. Public host descriptors do not
change.

An unknown persistent import identity keeps its original `SPX-G172` message,
path, and import span. Advisory help names bounded, escaped identity/module
labels and a quoted `semaprax query` command for the provider path already in
the validated module inventory. It neither guesses a replacement nor adds
import, source-repair, or filesystem authority.

Non-executable import prototypes for exact one-Bytes-plus-usize owner renewal
forward their existing owning parameter when the remaining operands are the
admitted scalar values, borrowed records, or borrowed `Slice<u8>`/`str` views.
The same internal source lane admits a monomorphic, effect-free Bytes writer
with exactly one `own Bytes` parameter, a Bytes result, and only scalar value
or borrowed `str`/`Slice<u8>` companions. Import validation independently proves
the actual current provider's nonallocating transitive body before admission;
the projection repeats that proof before forwarding the existing owner. A
matching signature alone is insufficient. Allocating, generic, ambiguous or
foreign-origin providers retain the ordinary refusal, and public scalar/host
export roots gain no Bytes result authority.
Factories retain their bounded default prototypes. Linked execution replaces
every prototype with the real provider body and independently revalidates
allocation reachability, ownership, loans and canonical cleanup. Forwarding
therefore grants no exemption for an allocating provider or aliased input.
No workspace graph, cleanup, loan or public ABI schema changes here. The
source-only regression additions await the shared qualification batch.

## Additive source Agent execution metadata (v070 candidate)

Source Agents with embedded deterministic operations or `model_wait_v1` metadata select `semaprax.workspace-semantic-graph.v4`. The existing graph body is preserved over its actual v1/v2/v3 base; the appended `agent_execution` object records `base_schema`, `authority: "none"`, and module/path-qualified checked Agent rows. Source rows follow the [owning syntax contract](LANGUAGE-NATIVE-AGENT-SYNTAX-V1.md#additive-embedded-execution-metadata-v070-candidate). Facts come only from the selected reachable closure after complete authenticated-source validation. No metadata means unchanged legacy schema and bytes. These descriptive facts grant no execution, storage, or publication authority.

### Selected native Rust imports in Project frontend projections

Explicit indexed Project frontend admission selects
`semaprax.workspace-semantic-graph.v5` and
`semaprax.project-semantic-graph.v5` when retained modules contain selected Rust
imports. The additive `indexed_rust_imports` object has `authority: "none"`
and an `imports` array ordered by module path and persistent import ID. Rows
record `id`, `path`, `rust_path`, `selected_index_digest`, `receiver`, `result`,
`effects`, and `failure_domain` (`null` for infallible imports). The existing
module/declaration/edge projection remains intact. Source and selected index
facts are checked by the [indexed native Rust Project route](NATIVE-RUST-INTEROP-V1.md).
No selected import means unchanged graph schema and bytes. This addition does
not add selected-index inputs to managed `ACTIVE` snapshot admission.

### Imports of generic declarations

`no_generic_cross_file_composition` is true of a v1 graph: no retained module
imports a generic function or type. A graph with such an import selects
`semaprax.workspace-semantic-graph.v7` or `semaprax.project-semantic-graph.v8`,
also when it has the facts of an earlier additive schema. Its last member, or in a
Project graph the last one before `law_modules`, is `generic_imports`:

```text
generic_imports: base_schema,authority,declarations
```

`base_schema` is the schema without these imports, `authority` is `"none"`, and
`declarations` lists the imported identities in order. In `nonclaims`, the first four
of the following replace `no_generic_cross_file_composition` and the last three
replace `no_cross_file_resource_interface_ownership_borrowing_or_lifetime_composition`.
In a Project graph all seven replace
`no_generic_resource_interface_ownership_or_lifetime_composition`:

1. `no_imported_generic_function_that_calls_a_function_declared_or_imported_by_its_module`
2. `no_imported_generic_function_outside_the_self_contained_scalar_form_except_checked_library_wrappers`
3. `no_imported_generic_type_except_admitted_flat_records`
4. `no_owned_generic_instance_in_web_exports`
5. `no_imported_interface_or_resource_except_the_compiler_owned_stdin_reader`
6. `no_imported_owned_or_borrowed_signature_outside_the_admitted_text_bytes_collection_and_closed_value_forms`
7. `no_imported_function_that_returns_a_borrowed_view`

The [self-contained form](#generic-functions-of-another-module) is the one above;
the library wrappers are the `Vec` and `Box` functions of `std`. The admitted owned
and borrowed forms are `borrow str` and `borrow Slice<u8>` parameters; `string`,
`Bytes`, `Vec`, maps and sets as parameters and results; and closed records and
two-case outcomes of those and of scalars. The digest domains
stay as they are. The graph references of a Workspace change and of a Project
rename name the schema of the graph that they refer to. No generic import means
unchanged schema and bytes.

### Explicit native law sources in Project graphs

A Project with one or more manifest v2 `law_sources` selects
`semaprax.project-semantic-graph.v6`. The graph retains its ordinary checked
module, declaration, and call-edge projection and adds `law_modules` from the
explicitly selected native source modules. Each typed law row includes its
persistent ID, closed selector, canonical scalar proposition, evidence
requirement, and source owner. `law_dependencies` records the exact persistent
function identity and clause kind selected by contract laws; independent
scalar relations have no function dependency. Both arrays are derived from
authenticated Project bytes and included in the graph digest. A Project
without native laws keeps its previous graph schema and bytes. These rows are
declarations, not proof or publication authority.

### Nested fresh-resolution attribution (OPT778 diagnostic tranche)

Fresh resolution now holds a fixed compiler-owned lowering label and nests labels
for function and instance loan plans, function and instance cleanup inventories,
canonical cleanup plans, yield profiles and final HIR validation. Instance discovery,
type/expression lowering and provenance construction remain within lowering. The
first refused reservation keeps its innermost label after return or unwind. Nested
budgets retain their existing independent unlabelled start and parent restoration.

Stage handles retain the existing budget Rc without allocating another control
block. Labels are enum values and static strings; there are no per-node formatted
labels, source-controlled names or hot-path logs. Staging changes neither budget
layout, debits, floors, ceilings nor failure selection. It identifies the operation
enclosing a refusal; it does not identify an allocator call or establish retained
heap/RSS, application recovery or a path-arena saving. OPT778 path representation
and accounting changes remain outside this diagnostic-only tranche.

### Fixed-arity lowering result extraction

Binary and conditional lowering retain their existing continuation scheduling.
Their finishing receivers precheck that every child result exists, then move a
pair or triple directly from the result stack into authored order. They allocate
no temporary result Vec and clone no child. Short stacks refuse before mutation
with the existing continuation invariant diagnostic. Variable-arity splicing and
all final HIR/identity, loan, cleanup and status construction remain unchanged.
Existing conservative forecasts remain unchanged. The saved split-off test oracle
compares full HIR/wire, canonical plans and reference outcomes, while a separate
requested-layout control isolates the eliminated two/three-element buffer. This
does not attribute any existing application reservation refusal to that buffer.

### Resolver path arena (OPT778 representation tranche)

Iterative expression lowering no longer owns or copies a complete path string per
continuation. Each frame retains a four-byte private coordinate into a per-call
arena. A node retains only its parent, its own edge (a static segment from one
closed spelling table and/or one checked decimal index), its checked accumulated
UTF-8 length and its creation height; no node repeats an ancestor prefix. Root,
contract, generic and synthesized spellings are borrowed unchanged. Coordinates
are construction state only: they are never source-membership evidence, never
intern or hash a public identity and never skip source, HIR, loan or cleanup
validation.

Final `ExpressionId` and local `ValueId` text is streamed back to front into one
buffer of the exact `scoped_identity` length: the same owner (including the
generic execution spelling), domain, decimal length and path bytes. The identity
bytes are charged with the formatting route's non-required reservation before
allocation, the shared carrier keeps its existing required charge, and the exact
buffer needs no capacity normalization. A refusal leaves the empty text the
formatting route left. The parent walk uses no scratch and visits at most one
node per path byte. `scoped_identity` remains the construction route elsewhere
and the independent oracle; the test-only recursive reference keeps text paths
through that encoder. Closure lowering, record-pattern traversal and synthesized
`for`/`for own` lowering are the receivers that require owned text; each
materializes once with an exact pre-allocation charge.

Node backing is required work: every allocation is debited before it is made, so
the cumulative debit covers the old/new overlap of growth; a refusal is sticky
and later coordinates spell empty text. Nodes above the frame-stack height are
released at each pop. Every edge is created after its event's first push and is
pushed at once, so at most one node is live per frame-stack slot and the backing
never exceeds the frame vector capacity. `RESOLVER_FRAME_BYTES` is therefore the
physical frame size plus one 20-byte node: a per-slot bound for frame and arena
storage together. Forecast formulas, budgets, floors, ceilings, the builder cap
and failure selection are unchanged; this constant is the only forecast input
that moves, by the node size minus the removed inline `String` slot. Its exact
numeric value and pinned builder phase peaks require a compiled build.
On macOS aarch64 with Rust 1.97.1, the compiler sources at `18142c8d0`
reported 476 bytes per slot, including the 20-byte node. All 19 path arena
and streamed identity checks passed. They compare the whole saved text
receiver's HIR, ordered loan and cleanup plans, graph and cache bytes,
foreign and malformed input diagnostics, and exact and short allocation
frontiers through Drop.

The unchanged Catalog and ShiftSim owners and compact Catalog Normalizer
builder passed at the current 128 MiB ceiling. In a separate 64 MiB run of
the same Catalog and ShiftSim fixtures before the status replay repair at
`7268e5fbe`, Catalog's forecast of 64,909,260 bytes fit, then live HIR
expression and type lowering requested 144 bytes with 74 remaining. ShiftSim
refused its static forecast at `src/response.spx` after 60,265,703 bytes of
retained output and a further 13,130,193-byte module forecast. These are
compiler ledger observations. Qualification of application admission at
64 MiB remains open.

The unchanged literal 1 MiB identity receiver keeps all three invocations and
full old HIR/work/static parity on success; physical refusal timing follows
actual requested backing. Each owned and borrowed receiver additionally has
measured full payment exact/one-short controls with first receipt, sticky zero
and one probes, allocation-free retry, unchanged debits and complete Drop.
`identity_resolution/tests/refusal_reference.rs` preserves the full historical
threshold body verbatim as source provenance, not a current execution claim.

The source-only ordinary call-census scratch-reuse candidate constructs the
complete 128-slot Names aggregate once per invocation in each of the linear,
indexed-directory, paired-joint and imported-modular owners. It resets the
packed count/filter scalar before each eligible function. Prior tail slots are
immutable loans into the same Program and are excluded by the active count;
resetting neither widens capacity nor grants a prior function's shadowing fact.
Overflow, incomplete traversal, generics, imports and rollback keep their
original decisions. The full existing insert/contains/walk/lookup invoices
remain reached; no completed proof tariff is removed after its producer ran.

The once-paid constructor A is `sizeof(Names)+sizeof(&mut Proof)+sizeof(&Names)`.
Each reset prepays R, the tuple of four usize scalars, two actual/formal mutable
Names loans, two shared scope loans and two control booleans, before writing the
count. For C eligible functions, the removed constructor contribution is
`(C-1)*A-C*R`; empty and one-function inputs can therefore regress. This equation
follows the eliminated per-function aggregate constructors, not a claim that a
completed invoice is no longer retained. Each immediate-old complete loop
remains a cfg(test) lexical expansion at its original signature, before new
state/payment. Whole-source byte inverses and all four complete old bodies are
retained. Authored controls compare every owner, capacity/incomplete/shadowing
and import cases, complete paired/imported mode6 callers and full Drop. They
are unexecuted; no positive application admission or physical heap claim follows.


The private Names census now has a prepaid closed-root selector before its
first binding-only walk. Literal and no-argument-call roots, and empty blocks
with one such tail, cannot add a local, closure parameter or match binding.
They retain each original ordered expression invoice and skip that walk and
callback. All other roots use the complete old bounded walk. The later call,
retention and local-callee visitors are unchanged. No constructor allowance, comparison, bound or semantic check
is discounted by this selector. Its own actual/formal, branch and field loans
are paid before use, including fallback. The complete immediate old four
callers remain independently executable, with original Names scratch reuse and
length filtering. Original719 tiny-loss controls keep their explicit oldstage;
separate full current controls report actual tiny, dense and fallback results.
All controls are source-authored and unexecuted. Whole application admission
and scoped production qualification at existing limits remain required.

In mode six each joint or modular call census now constructs and prepays one
129-frame stack for its binding walk (#3300, #3301). A new walk writes slot
zero and each child frame before reading it, including after depth or name
overflow. Only immutable source references survive in the inactive tail.
Each function still resets its own names. Every root keeps the selector fee,
and a closed root still skips the walk. Independent censuses pay separately.

The previous joint owner built one stack per open root. The modular owner
built one per function with an open root. For either prior count `N`, the
forecast change is `(1 - N) * size_of::<[Option<(&Expr, usize)>; 129]>()`.
Empty and all-closed censuses now pay an extra stack, 2,064 bytes on 64-bit
hosts. This changes a forecast component only. It grants no additional
allocation budget and establishes no application admission result.
