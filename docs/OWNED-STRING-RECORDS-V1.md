# Owned String Records v1

Audience: language users and compiler contributors.

Status: additive internal implementation and focused gates authored. Verification
is pending until the remaining OPT implementation batch is complete. This is not
public ABI, hosted release or completed-ticket evidence.

The profile admits acyclic monomorphic records containing owned `string`,
owned `Bytes`, the eight direct Copy scalars, and further records with those
fields. At least one String leaf selects this profile. Independent source and
HIR walks enforce the cleanup bounds: depth 64, 256 owned leaves, and 4096
visited fields. Generic records, arrays, views, maps, callables, classes,
variants and resources do not become part of this profile.

A field may also be an `Option` or `Result` that owns text or bytes; see
[Owning outcomes in a field](#owning-outcomes-in-a-field).

A parameter is `own` or `borrow`; where the mode is not written, the body
chooses it ([below](#a-mode-that-is-not-written)). Results own their leaves.
Constructors stage fields in source order. Owned calls stage arguments left to
right and transfer them together at the existing call commit boundary.
Immutable updates require an exact named owned base, stage replacement leaves
in order, transfer retained leaves, and settle superseded leaves through the
canonical partial-update plan. Whole String replacement is a separate profile.

Owned destructuring binds every owned terminal; nested records require exact
recursive patterns. A borrowed destructure never grants cleanup authority.
Ordinary String reads retain their existing clone semantics, including owning
reads through record projections. Double record moves, borrowed updates,
borrow escapes and owned wildcards reject at compile time.

String leaves use `core.string.drop` in the existing recursive lifecycle shape.
Construction and independent replay accept exact String terminals, preserving
canonical structural inventory and runtime cleanup order. Immutable updates
select CleanupPlan v9 or a validated later composition. Failure selection stays
sticky; postconditions and non-result cleanup precede result publication.

Graph v69 composes exact bounded owned String-record storage with ordinary
authenticated loans. It retains the complete HIR and LoanPlan replay boundary,
the existing ordered cleanup facts and loan origins, and an authority-free
`semaprax.owned-text-record-loans.v1` selector. Frozen Graph v26–31 and the
legacy/evidence renderers continue refusing non-projected-Bytes loan composition.
Native-import composition gains no new admission through this profile.

## Owning outcomes in a field

```semaprax
@id("row") record Row { @id("row.id") id: i64, @id("row.note") note: Option<string>, }

@id("row.size") fn size(row: own Row) -> i64 {
    match own row {
        Row { id, note } => match own note { Some(x) => id + string_len(x), None => id, },
    }
}
```

A record without type parameters stores `Option<string>`, `Option<Bytes>` and
each `Result` of [Owned Prelude Strings v1](OWNED-PRELUDE-STRINGS-V1.md) and of
[Generic Owned Result v1](GENERIC-OWNED-RESULT-V1.md), beside the other fields of
this profile and beside a `Vec` of
[Nested Owned Collection Records v1](NESTED-OWNED-COLLECTION-RECORDS-V1.md).

The record owns the field as one leaf with the lifecycle `core.variant.drop`,
whichever case it holds. Scope exit, a failed argument and a replaced field
release the live payload once. The value enters by construction or
`row with { note: … }` and leaves by `match own row`; whole records move and are
borrowed as before, and `row.id` reads the other fields. An arm of
`match own row` may give such a value: `note` itself, one built there
(`Some(name)`, `None`, `Err(id)`), or the result of a call, a block or a branch.

| Form | Diagnostic | What to write |
| --- | --- | --- |
| `row.note` | `SPX-O117` | `match own row { Row { id, note } => … }` |
| `match borrow row { Row { id, note } => … }` | `SPX-O117` | the same with an owned `row` |
| `row.note = …;` | `SPX-U109` | `let next = row with { note: … };` |
| An arm that gives `note` on one path of a branch and keeps it on the other | `SPX-H006` | take it on both: `if keep { note } else { let rest = note; None }` |
| `Vec<Row>`, `Option<Row>`, `Result<Row, E>` | `SPX-T223` | `note: string, has_note: bool` |
| A case field of type `Row` or `Option<string>` | `SPX-T215`, `SPX-T268` | the fields in the case, with `note: string, has_note: bool` |
| The field in a class, in a generic record or beside `[u8; N]` | `SPX-T234`, `SPX-T223`, `SPX-T268` | a record without type parameters |
| `requires` on the record | `SPX-C104` | the rule on the functions that take the values |
| `use type` of the record where modules are linked one by one | `SPX-G172` | `note: string, has_note: bool`, or a Project without a `profile` |

The gates are `language::owning_record_outcomes` and
`project::program_main::an_imported_record_owns_an_optional_text`.

## Carrier and gates

The physical private leaf carrier is eight bytes aligned to eight: a native
String pointer or an aggregate Wasm owned UTF-8 token. Native owned shells keep
those fields inert while canonical plan locals hold live owners. Borrowed
native signatures carry typed leaf aliases, including aliases through nested
record paths. The frozen public Bytes field size, classifiers, descriptors and
export profiles are unchanged. New String records gain no public export ABI.

The `language` harness module `owned_string_records_v1` owns canonical source
and graph round trips, exact projected String lifecycle assertions, default
parameter/double-move/update-base refusals, forged ownership and cleanup order,
repeated interpreter envelope replay, C11 O0/O2 allocation settlement through a
foreign/duplicate-free detecting allocator, and repeated aggregate Wasm calls
with a bounded owner arena. `aggregate_layout::tests` independently forges the
String field kind to Copy and Bytes and checks both target layouts. Existing
String-record signature refusal controls now use an unsupported array field,
so the stable SPX-T309 boundary remains exercised rather than removed.

The broader #599 request remains open until the authored gate runs and any
remaining requested record shapes are implemented. Map transport and expanded
Wasm Text Toolkit profiles have separate owners and are not implied here.

Invariant-bearing records remain outside this private executable profile.
Their clauses remain available to graph/schema/webapp projections, while
String-record parameter/result/layout admission refuses them until production
checks preserve their owned values. Source classification checks authored
clauses; independent HIR classification checks the reserved synthesized
`<record-id>#invariant` declaration. This avoids silently executing an
unenforced invariant when the new layout is selected.

The additive [Owned String Transfer v1](OWNED-STRING-TRANSFER-V1.md) defines
explicit named-owner `string_take` separately. Its source implementation and
owning gates await qualification; it preserves this document's default clone
behavior and does not imply general projected moves or public ABI promotion.

The source-only type-admission allocation tranche keeps scalar and zero-argument
nominal entry/finish frames inline, evaluates generic classifiers only for
nonempty argument lists, and uses cache-first flag queries for presence and
ownership checks. Arbitrary cached facts retain precedence over recomputation.
The independent text classifier borrows exact monomorphic fields and tracks
structural types on its active path instead of formatted cycle keys.
String discovery borrows identity substitutions and moves each fallible compound
substitution into its visited set without a second type clone. Foreign or
missing type parameters retain the original substitution refusal.

Complete pre-change eager/type-facts and owned-text walks remain test-only
oracles in their owning source files. `type_admission_tests` and
`owned_text_record::tests` author verdict parity, arbitrary-cache precedence,
foreign/missing parameters, invariant and cycle refusals, repeated siblings,
exact 64/65-depth, 256/257-leaf and 4096/4097-field boundaries, plus literal
allocation and complete Drop controls. Existing hostile HIR and backend gates
remain required. These controls have not been executed for this tranche;
allocation reductions are source hypotheses until the coordinated verification
round. The reserved invariant declaration probe now streams the exact declaration bytes
plus `#invariant` into the existing declaration map. Stored declarations and
borrowed suffix queries compare in the same complete UTF-8 byte order; arbitrary
exact declaration presence retains the original refusal regardless of kind.
`declaration_index::invariant_lookup::tests` authors full owned-key parity,
UTF-8/empty/colon/NUL/suffix/long-identity neighbors, literal zero query heap
allocation, and complete index Drop controls. The full owned probe remains the
independent oracle; no map scan, directory, cap or admission bound is introduced.
This followup also awaits coordinated execution.

The borrowed field-substitution identity shortcut names every current leaf
`ResolvedType` variant explicitly. New variants must be reviewed by the compiler
exhaustiveness check; nominal arguments, function types and type parameters
retain the original fallible substitution route and saved owned oracle.

## Paid executable classification and local observations

The independent executable validator pays text containment, bounded text-record
admission and collection-record fallback backing before acquisition. Borrowed
root and retained field types replace discarded owning clones; owned generic
substitutions remain complete, with constructor funding before their worklists,
argument vectors and callable result boxes. The exact borrowed invariant lookup
retains arbitrary stored declaration presence and complete UTF-8 byte ordering.
The original depth, visited-field and owned-leaf bounds, active-path cycle rules,
structural type equality, field order/owner/origin checks and traversal order
remain the admission authority.

`hir/validation/executable_profiles.rs` holds pure observations for known
zero-argument, non-generic nominal records in one primary validation invocation.
The immutable DeclarationIndex is retained by reference; borrowed keys come from
that exact index, and validator clones share the same paid directory. Generic,
callable and unknown types keep the complete uncached classifier route. A memo
observation never skips expression validation or changes its semantic ordering;
every request and hit still authenticates sticky refusal through a zero-byte
reservation. The directory and reference-counted carrier are paid before
construction and retained through actual Drop, with no persistent or fingerprint
authority. Full independent prior classifiers remain test-only receivers.

This is source-authored private funding work. Focused cold/warm, exact/short,
forgery, separate-index, substitution and real allocation-through-Drop controls
require coordinated execution. It does not establish complete validator funding,
whole-application fit, a new cap, backend promotion or public support.

## A mode that is not written

This rule covers every parameter whose type owns data, not only these records:
vectors, maps, sets, boxes, records, classes and tuples that hold a `string`,
`Bytes` or one of these, `Option` and `Result` with such a part, and declared
variants that hold one. It is a rule of the parser, so `fmt`, `doc` and `graph`
show the chosen mode.

The mode is `own` where the body gives the value or an owned part of it away:

- it is returned, or is the value of the body;
- it is bound or assigned to a name, or the body changes it;
- it is stored in a record, variant, list or map;
- it is passed to an `own` parameter, written or chosen, or to a compiler
  operation that takes it;
- `?`, `for x in own`, or a `match` that moves a payload takes it apart.

Otherwise it is `borrow`, and the caller keeps the value. Reading a `string`
field copies it, so it gives nothing away. Functions that call each other get
the fewest `own` modes that satisfy all of them.

`str` and `Slice<u8>` without a mode are `borrow`. A `match` without a mode on
such a parameter is `match borrow` when every case has an arm, the arms yield
scalars and keep their payloads; otherwise the parameter is `own`.

A written mode is untouched. A type that owns nothing has no mode, and neither
a bare `Bytes`, a type that mentions a type parameter, a resource nor a
signature without a body gets one. A call of an imported function is read as
borrowing; where that function takes the value, `SPX-O102` asks for `own`.
A wrong choice is never silent: it is an ownership error of the chosen mode,
and `SPX-O101` after a call names the place that made the parameter `own`.
`fmt` of a Project knows which imported records own data from the other files.
