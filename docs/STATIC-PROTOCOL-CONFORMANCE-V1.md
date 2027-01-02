# Static Protocol Conformance v1

Audience: language users, compiler contributors, agent authors, and reviewers.

Status: implemented bounded profile; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md). Historical local,
authoring-time, ignored, or separately provisioned observations below retain
their narrower scope; public promotion and broader product completion remain
separately gated.

Static implementations bind local protocol requirements to existing functions
by persistent declaration identity. The compiler checks them before backend
HIR resolution. They add no dispatch instruction, protocol value, runtime
witness table, ABI, or receiver conversion; ordinary calls keep their checked
behavior.

```spx
module geometry;

@id("geometry.point")
record Point { @id("geometry.point.x") x: i64, }

@id("geometry.read-x")
protocol ReadX {
    @id("geometry.read-x.get")
    fn get(self: Self) -> i64;
}

@id("geometry.point.read-x")
impl "geometry.read-x" for "geometry.point" {
    "geometry.read-x.get" = "geometry.point.get";
}

@id("geometry.point.get")
fn get(point: Point) -> i64 { point.x }

@id("geometry.main")
fn main() -> i64 { get(Point { x: 7 }) }
```

The formatter preserves both protocol requirements and implementation tables,
including explicit IDs. It emits protocols after host-import interfaces,
implementations after protocols, and ordinary functions afterward, retaining
source declaration/member order within those groups. Formatting no longer
silently drops protocols. Programs without protocols or implementations retain
their ordinary canonical source bytes.

## Admission rules

An implementation requires an explicit `@id`; the protocol and receiver strings
identify declarations rather than paths or display names. The receiver is a
local explicitly identified monomorphic record. The protocol and every bound
requirement have explicit local identities. Each required method appears
exactly once, no unknown method appears, and a function cannot satisfy two
members of the same implementation. A protocol/receiver pair has at most one
local implementation.

Every bound function is an explicit, monomorphic, top-level local function other
than `main`. The first required parameter must use `Self` or the protocol's name;
that parameter's type is replaced with the selected record type for comparison.
Parameter order, parameter ownership modes, all remaining types, and result
type must match exactly. Parameter display names need not match. Protocol v1's
existing closed type rules still apply: no generic arguments, no `Self` result
or nonreceiver parameter, and no newly widened protocol signature vocabulary.

Protocol signatures have no effects or preconditions in this syntax. A bound
function therefore declares no effects and has no `requires` predicates. Its
ordinary `ensures` predicates remain allowed and are checked by the existing
language pipeline. A matching signature alone never establishes a valid body,
ownership plan, cleanup plan, effect closure, or target profile: ordinary source
verification and HIR resolution remain mandatory before backend consumption.

Implementation IDs share the declaration namespace with functions, records,
fields, variants/cases/payloads, class methods, resource lifecycle declarations,
host interfaces/imports, protocols, and protocol methods. Prelude IDs also remain
reserved. Original workspace ASTs are checked before imports become synthetic
local stubs, preventing imported functions/types from impersonating local
implementation targets. A workspace-wide source identity check also catches
collisions involving protocol/implementation IDs absent from the runtime graph.

New implementation and selector IDs contain 1–240 ASCII letters, digits, `.`,
`_`, `:`, or `-`. Implementation IDs additionally reject `auto:` and `semaprax.`
prefixes. This is a deliberately closed selector vocabulary, not a migration of
every legacy declaration's identity grammar. Display renaming an implementation
function does not change its binding because the table contains its stable ID.

## A protocol bound on a function

The single-file addition for [#3077](https://github.com/wavect/semaprax/issues/3077)
has a separate focused gate. The v0.4.0 evidence above covers the original
implementation tables only.

An ordinary function can constrain one type parameter by the name of a local
protocol. With the declarations above, the following function accepts two
points. Its result for the example call is 11.

```text
@id("geometry.total")
fn total<T: ReadX>(a: T, b: T) -> i64 {
    a.get() + b.get()
}

total<Point>(Point { x: 4 }, Point { x: 7 })
```

A second record can use the same function by implementing `ReadX` with its
own table. A free function with a matching signature alone is insufficient.
An implementation can rename its target without changing the table, since
the binding uses the function's stable ID.

* Write one bound as `<T: Protocol>`. The function must be effect-free, have
  a direct parameter of type `T` and use an ordinary local identity in the
  selector vocabulary above. The bound does not apply to a record, class
  method, law, entry function or session clause.
* A direct parameter such as `a` supplies the receiver of `a.get()`. Additional
  arguments follow that receiver in source order. The protocol declares the
  method, and the implementation supplies its target. A binding that shadows
  a receiver or implementation inside the bounded body is refused.
* Give one concrete record type at a call. It may be omitted when the first
  direct argument of type `T` has a type known to the parser, as with a
  record literal or a local initialized by one. Canonical formatting retains
  the bound and writes the inferred type. All arguments still have to match.
* The compiler checks a concrete body for every local implementation, even
  one never called. At least one implementation must exist. Substitution
  covers direct parameter and result types. Nested type constructors,
  forwarding an abstract bound, imported implementations and runtime
  dispatch are outside this addition.
* A missing implementation gives `SPX-Q107` with the concrete type and the
  required protocol. An unknown protocol or method also gives `SPX-Q107`.
  More than 256 specializations or more than 1 MiB of function source summed
  across them gives `SPX-Q109`.

The parsed function stores the name in `FunctionAnnex::ProtocolBound`. Before
ordinary single-file verification and HIR resolution, the compiler validates
the original implementation tables and builds private concrete functions.
The verifier checks their bodies, effects, contracts and calls using the
ordinary rules. The interpreter, native compiler and Wasm emitter consume
the same direct calls. For a file with bounds, `graph` adds `protocol_bounds`
in function order. Each row has the written function ID, parameter name,
protocol ID and an `instances` array in implementation order. Each instance
identifies the receiver, implementation and concrete HIR function.

The `language` harness filter `printing_web::protocol_bounds` covers the
canonical round trip, graph mapping, two implementations across the engines,
and missing, incompatible and shadowed bindings. All five cases passed locally
at `057a62a95`.

## Required fields on a function

Status: implemented for [#3888](https://github.com/wavect/semaprax/issues/3888)
with 12 field constraint regressions passing locally. The interpreter, native
C and Core Wasm agree on the two record layouts and contract failure.

An ordinary function can require fields of its type parameter without a
protocol or an implementation table. The following accessor reads `amount`
from any local record that declares it, at any offset.

```text
@id("bill.amount")
fn amount_of<T: has amount: i64>(item: T) -> i64
    requires item.amount >= 0
    ensures result == item.amount
{
    item.amount
}

amount_of<Invoice>(invoice) + amount_of<Refund>(refund)
```

* Write one to 16 fields after `has`, separated by commas. Each has a name
  and an exact type. There is no subtyping, and a nominal field type matches
  only the same declaration.
* A record satisfies the constraint when it is local, has an explicit `@id`
  and no type parameters, and declares every required field. Other fields and
  the field order do not matter. A field without an explicit `@id` counts as
  private and cannot satisfy a requirement.
* The body and contracts can read only the required fields of a parameter of
  type `T`. They cannot name the whole value, pass it on, return it or shadow
  it. This keeps the signature a complete statement of what the body needs.
* The constraint does not change ownership. Write `item: T` for records of
  Copy fields and `item: borrow T` for records that own a value. One function
  does not accept both kinds, since the ordinary rules refuse one of them with
  `SPX-O001` or `SPX-O002`. Moving an owned field out of `borrow T` is
  `SPX-O108`.
* The type argument can be omitted under the same rule as for a protocol
  bound, and canonical formatting writes it.

The parser stores the fields in `FunctionAnnex::FieldBound`. Before source
verification, each record type named by a call gets one private concrete
function with the identity `<function>#fields[<record>]`. Records keep their
own identities and layouts, and every engine receives an ordinary field
projection. An unused function is checked with one local record that satisfies
it, and is refused when there is none.

For a file with such functions, `graph` adds `field_bounds` in function order.
Each row has the function ID, parameter name, required fields and `instances`
sorted by record ID. An instance names the record, the concrete function and
the field identity bound to each requirement.

An unsatisfied constraint or an undeclared read gives `SPX-Q107`. More than
256 specializations or 1 MiB of expanded function source gives `SPX-Q109`.

Limits: one type parameter, single-file programs and effect-free functions.
Calls from class methods, quantifiers over `T`, forwarding `T` to another
bounded function, generic records, classes, imported records, nested field
paths and field updates are outside this addition. `doc` shows the type
parameter without its constraint, as it does for a protocol bound.

The `language` harness filter `printing_web::field_bounds` covers this section.

## AST and read-only facts

`Program.implementations` holds `ProtocolImplementation` values with
`stable_id`, `explicit_id`, `protocol_id`, `receiver_id`, `members`, and `span`.
Each `ProtocolImplementationMember` holds `method_id`, `function_id`, and `span`.
These remain canonical source declarations. Resolved runtime Program schemas
and existing backend function representations remain unchanged.

`static_protocol::validate(&Program)` validates the static declaration rules.
`member_matches(protocol, method, receiver, function)` only answers signature
eligibility; it is not complete source or identity admission.
`static_protocol::facts(&Program)` first bounds/derives the table and then
requires successful full single-module HIR resolution. It returns a JSON Value
with schema `semaprax.static-protocol-conformance.v1`, path/module provenance,
sorted protocol/method inventories, and sorted implementation/member tables.
`full_source_admitted` is true only on this public full-verification route.
Source type strings are explicitly labeled as display projections, not resolved
HIR type identities. No report grants source or execution authority.

The crate-private `declaration_facts` seam provides the same source-owned table
with `full_source_admitted:false` for callers already holding independently
admitted workspace HIR and source facts. Image query owners bind this table to
that retained source and image revision; the table does not deserialize or
replace HIR. Facts use stable-ID ordering, while source formatting preserves
declaration order.

Bounds are 256 protocol declarations and implementations per module, 256
requirements/bindings per declaration, 4,096 total requirements and separately
4,096 total implementation bindings per module, and 64 parameters per method.
The workspace identity check accepts at most 16 modules and 65,536 source IDs.
Fact construction uses a conservative 4 MiB JSON string/entry charge before
cloning report arrays; individual report strings are bounded to 4,096 bytes,
and type names are checked before formatting. These charges bound report
construction, not the entire source AST, HIR, process heap, or RSS. Existing
source, graph, and target profile bounds still apply. New formatter output uses
the existing bounded writer, with additive metadata accounting.

## Legacy behavior and remaining evidence

The frozen `protocol-check` v1 projection has an explicitly empty conformance
section and cannot honestly represent real implementations. It rejects any
impl-bearing source with `SPX-Q110` instead of emitting that section. Its
existing v1 envelope verifier remains unchanged. Protocol-bearing canonical
source/revision bytes change because declarations previously disappeared during
formatting; the existing pinned protocol-envelope golden remains owned by the executable
replay/compatibility tests. Its bytes must not be guessed or silently changed
by documentation maintenance. The implemented regression corpus is HOSTED GREEN. The runtime graph schema
lattice is not expanded by these source facts.

`SPX-Q106` covers invalid explicit/local targets and static declaration grammar;
`SPX-Q107` covers incomplete, repeated, or incompatible bindings;
`SPX-Q108` covers identity and duplicate protocol/receiver collisions;
`SPX-Q109` covers capacity; `SPX-Q110` closes legacy projection on real impls.
Existing parser errors and protocol signature/identity `SPX-Q104`/`SPX-Q105`
diagnostics retain their meaning.

Core evidence is authored in `tests/projections/static_protocol_conformance.rs`: canonical
source round trips, real admitted facts, display-rename stability, exact local
inventory, ownership/signature/effect/precondition rejection, body verification,
duplicate identities/pairs/functions, bounds, and legacy projection refusal.
Workspace/image/candidate integration has separate owning regressions. The v0.4.0 release regression corpus is HOSTED GREEN. Cross-module protocol implementations, generic
conformance, inherited/default methods, dynamic dispatch, runtime witnesses,
and protocol-typed public APIs remain unsupported.
