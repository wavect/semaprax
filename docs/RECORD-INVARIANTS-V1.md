# Record Invariants v1, Variant Equality, and Case Or-Patterns

Audience: language users, tool authors, and compiler contributors.

Status: Partial. This tranche adds three source forms that shorten entity-style
programs: invariants on records, `==`/`!=` on payload-free variants, and
or-patterns over payload-free variant cases. Evidence lives in
`tests/language/record_invariants.rs`, `tests/project/record_invariants.rs`,
`tests/language/payload_free_variants.rs`, and `examples/record_rules.spx`.

## Record invariants

```text
record Team {
    name: string,
    seats: i64,
}
    requires string_len(name) >= 2
    requires seats >= 1
```

Zero or more `requires` clauses follow a record's closing brace, one per line,
indented four spaces in canonical form. Each clause is a `bool` expression over
the record's fields by bare name and may call effect-free functions and the
compiler-owned string functions. Source verification checks the clauses
exactly like the preconditions of a function whose parameters are the fields:

| Code | Meaning |
| --- | --- |
| `SPX-C101` | The clause is not `bool`. |
| `SPX-C102` | The clause calls a function with effects. |
| `SPX-T269`, `SPX-T270` | The clause names a host or command I/O operation. |
| `SPX-T202` | The clause names something that is not a field, function, or builtin; the help lists the fields. |
| `SPX-C104` | A record that owns something other than a `string` (`Bytes`, a `Map`, an owning `Option` or `Result`) has no ownership-preserving invariant check; this profile refuses it, with this one message at the clause. |
| `SPX-C103` | The record is generic; v1 admits invariants only on non-generic records. |

Executable records with Bytes, resources, Vec, Box, or other non-string owners
refuse invariant clauses with `SPX-C104` before HIR or backend admission. The
graph/webapp exception below applies only to direct string fields and Copy
fields; it does not exempt executable owned records.

Semantics: every new value of the record satisfies its clauses. A record
literal, a `base with { ... }` update, and a field assignment `t.f = v;` each
check the value they produce, in clause order; the first false clause fails the
enclosing function with the ordinary contract-failure status of a failing
precondition (`semaprax.contract.v1`, code 1). Copying an existing value checks
nothing, because every value was checked when it was produced.

Production checks also apply inside another record's clause and inside
ordinary function contracts. The typed site inventory includes the synthesized
clause preconditions before rewriting; generated check plumbing is not itself
rewritten, so a check does not recursively wrap its own input.

Lowering happens once, in HIR resolution. A record `Name` with invariants gets
the synthesized function `Name#invariant(fields...) -> bool` whose `requires`
are the clauses, and, for a Copy record, `Name#check(value: Name) -> Name`
whose precondition calls it. Literals and updates become `Name#check(...)`
calls, and `t.f = v;` assigns `{ let #value = v; let #record = Name { ...,
f: #value }; #value }`, whose literal is checked. Evaluation order is
unchanged: initializers still run in authored order and the assigned value runs
before any field is read. `#` cannot occur in a source identifier, so the
synthesized names never collide. Every backend that executes a program,
also one that prints, therefore enforces the clauses through its ordinary call and contract path: the
reference interpreter, native C (`run --native` prints
`requires <clause> in <record id>#invariant` with the field values), and Core
Wasm (`spx_contract_fail`). The semantic graph carries the clauses as the
`requires_graph` of the `#invariant` function node, and `semaprax doc` lists
them as the record's `Invariants`.

In a single file, a record that owns a `string` is checked at a literal, the
positional form and a `with` update when every field is a `string` or a scalar,
and every clause reads scalar fields and `string_len` of a text field and
nothing else. Its `Name#check(value: own Name) -> Name` states the clauses
itself, over `value.field`, so a failure reports `requires value.n >= 0` in
`<record id>#check`; the texts that were built are released with that call's
frame. Such a record is admitted only as the value itself, not as a field of
another record. No field of it is written in place: `rows[i].n = v` and
`vec_update_field` are `SPX-T320`, and `row.n = v` is `SPX-U109`, each naming
the clause.

Elsewhere, in a Project or with another clause, the additive
[Owned String Records v1](OWNED-STRING-RECORDS-V1.md) executable layout
excludes the record: it gets `Name#invariant` without `Name#check`, its clauses
verify, format, reach the graph, and become validation rules in
`semaprax webapp`, which enforces them in the browser and on the server, and a
program that constructs or passes it is refused with `SPX-T309`, which names
the clause; the two ways out are to remove the `requires` and state the rule on
the functions that take the values, or to keep the `string` out of the record.

### In a Project

A module of a Project may declare such a record and produce it anywhere the
module may use a record. Another module cannot import the record; it calls the
declaring module's functions instead. A clause may call an imported function:
that dependency belongs to the record, so its `call` edge names the record's
identity as the caller.

`#invariant` and `#check` are not declarations of a source file, and the graph is
not believed about them. The compact declaration index, the declaration
reconstruction, and the call-edge replay each derive both functions from the
authored record: identities, names, parameters, result, and every clause, plus the
check around every literal, update, and field assignment. A graph with a missing,
additional, or altered function, or with an unchecked production, is refused with
`SPX-G173`. Clauses are compared node by node, with these limits: a block with a
statement other than `let` is compared by its source span only, and the identity of
a compiler-owned function, a method, a name bound inside the clause, or a case or
field of an imported type is not derived again.

The three validators share that derivation, which never calls the lowering. So
that an error in it cannot make all three agree, the compact declaration index
also reads the clauses a second way: the authored clauses of each record and the
preconditions of its `#invariant` function must have the same number, order, and
source spans. That reading shares no code with the derivation. It proves that no
clause is lost, moved, or invented; what a clause says is compared once, by the
derivation.

Nonclaims: invariants on classes, variants, or generic records; invariants
that relate several records; static discharge of the checks.

## Equality on payload-free variants

`a == b` and `a != b` are admitted when both operands have one non-generic
variant type whose every case has no payload, including against a constructor
such as `Status::Done {}`. The result is `bool` and compares the case. Both
verifiers share the admission check; a variant with payloads needs `: Eq` as
described below and is otherwise `SPX-T207`, whose help names `match`. The HIR keeps the ordinary `binary` node over the nominal
operands; the interpreter compares the authenticated case, native C compares
`spx_tag`, and Wasm compares the `i32` tag at offset zero.

## Derived equality on Copy records and payload variants

Status: Partial. The three-engine checks cover single-file programs.

```text
record Point : Eq { x: i64, y: i64, }
variant Shape : Eq { Dot, Square { side: i64, }, }
```

`==` and `!=` compare two values of one non-generic record or variant whose
declaration derives `Eq`. `Option<i64>` needs no declaration. The opt-in is
required because a comparison exposes every field: a record that wraps a secret
or an identity, such as `Secret<T>`, keeps its `SPX-T207`.

Each operand is evaluated once, the left one completely before the right one,
and neither is moved. Two variants compare their case first and then only the
payload of that case; fields compare in declaration order with the rule of their
own type. A `NaN` field therefore makes a value differ from itself, and `0.0`
equals `-0.0`. `a != b` is always `!(a == b)`. A comparison cannot fail.

A field is a Copy scalar (`i64`, `i32`, `u8`, `usize`, `char`, `f32`, `f64`,
`bool`), a payload-free variant, `Option<i64>`, or another type that derives
`Eq`, where the record or variant may hold such a field at all. One comparison
reaches at most 32 levels and 4,096 fields. `SPX-T207` refuses:

- an opt-in on a generic, recursive or larger type, or with another field type,
  at the declaration;
- `==` on a type without the opt-in, on operands of two nominal types, and on
  generic instances other than `Option<i64>`, at the operator.

A generic body such as `fn same<T>(a: T, b: T) -> bool { a == b }` accepts a
type argument that derives `Eq`; another one is refused at the operator, and the
help names the call. `Option<i64>` is not a type argument (`SPX-T225`).

The formatter writes `: Eq`, and the source revision includes it. The graph
keeps an ordinary `binary` node over nominal operands and lists the declarations
in the additive member `derived_equality`. The resolved type and the declaration
index both keep the opt-in, through the checked-module cache and Project linking.
HIR validation does not trust source verification: it refuses a program whose
types and index disagree about an opt-in, and a nominal comparison whose type, or
the type of a field it reaches, has no opt-in or another shape (`SPX-H006`). A
payload-free variant and `Option<i64>` need none. Native C and Core Wasm check
the opt-in and the shape again before they read a field, and the interpreter
stops at a value that has no rule. A caller that forges the opt-in in the types
and in the index alike states a different program; validation has no source to
compare it with.

Contracts may use the comparison and check it at run time. The static proof
routes have no sort for a record or variant and report the clause as
unsupported. The imported-type regression exercises the linked interpreter,
graph and opt-in metadata. Native and Wasm execution of that imported example
remain unverified. Classes, `[u8; N]` and `u32` fields, ordering, hashing and
source shorthands that look for `{` directly after the declaration name remain
outside this scope.

The owning gates are `language::copy_equality` and the unit test
`hir::variant_equality`.

## Or-patterns over payload-free cases

```text
match status { Status::Todo {} | Status::Doing {} => true, Status::Done {} => false, }
```

In a plain value `match` over a variant, `|` may join case patterns of the
scrutinee's own variant whose cases carry no payload. Each alternative covers
its case for exhaustiveness. Rejected shapes keep stable diagnostics: a payload
alternative is `SPX-M105`, a duplicate or already-covered case `SPX-M102`, a
foreign case `SPX-M103`, a mixed literal/case or-pattern `SPX-T254` (its help
names the admitted forms), and an explicit `match own`/`match borrow`
`SPX-O117`.

Such an arm may carry a `bool` guard under the
[General Loop Match guard rules](GENERAL-LOOP-MATCH-V1.md#guards-and-coverage),
in or outside loops: the guard runs once, after one of the cases matched; false
falls through to later arms in order; a guarded arm adds no coverage. The owning
gate is `language::payload_free_variants`.

The HIR keeps one arm whose pattern is an `or_pattern` of
field-less `variant_pattern` alternatives (Graph v16, as for every refutable
node). The cleanup plan and its independent replay test one `VariantCase`
decision per alternative, all selecting the arm's single entry block; the
interpreter, native C, and Wasm test the case tag against each alternative.

## Payload-free variant fields in Copy records

Executable Copy records may contain direct non-generic variants whose cases
have no payload. Their private target-specific tag carriers reuse the canonical
variant layout, including nominal case identities in the record's nested digest.
Projection, copying, by-value calls and ordinary record updates preserve the
selected case on the interpreter, native C and Core Wasm routes. Payload-bearing
and generic variant fields remain outside record-layout admission; the refusal
names the containing field and its source span. This adds no public aggregate ABI.
