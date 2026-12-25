# Explicit Mutation v1

Audience: language users, tool authors, and compiler contributors.

Status: implemented bounded profile; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md). Historical local,
authoring-time, ignored, device/simulator, or separately provisioned evidence
below retains its narrower scope; public promotion, registry publication and
broader product completion remain separately gated.

## Objective

SEMAPRAX remains immutable by default. This profile adds a restricted,
end-to-end way to mutate local values explicitly; other mutation forms remain
closed:

- Local bindings may declare mutability with a `mut` modifier directly after
  `let`: `let mut total = 0;`. Plain `let` stays immutable.
- A new statement form `<binding> = <expr>;` stores the fully evaluated value
  of `<expr>` into an existing mutable local.

## Syntax and canonical form

```text
let mut x = expr;      // mutable local binding
x = expr;              // assignment statement
```

The canonical formatter renders both forms exactly as written above; inside a
block each statement ends with `;`, and single-line projections use the same
spelling (`{ let mut x = 1; x = x + 1; x }`). There are no compound
assignment operators (`+=` and friends do not exist), no assignment
expression, no destructuring assignment, and no `mut` parameters. Because the
expression grammar admits no `=`, `(x = 2)` fails to parse
(`SPX-P106`) and `x = y = 3;` cannot chain.

## Semantics

Parameters, match bindings, contract bindings and plain `let` bindings remain
immutable. Assigning to any of them produces a compile-time diagnostic. The
supported assignment semantics are restricted:

1. The assigned value is evaluated completely before the store; checked
   arithmetic failure statuses propagate exactly as they would from the same
   expression in an initializer position, and execution order stays strictly
   left-to-right.
2. Types must match the binding type exactly; there is no implicit
   conversion between scalar widths or between scalars and aggregates.
3. The target reuses the original `let` binding's stable [`ValueId`](RFC-0001.md);
   assignments create no new value identity, and re-declaration through
   shadowing rules is unchanged.

## Admitted slice (Explicit Mutation v1 only)

Assignment targets and assigned values must be checked Copy scalar values
(`i64`, `i32`, `u8`, `usize`, `char`, `f32`, `f64`, or `bool`) or the Copy
aggregates described below, with value ownership. Other values are rejected
at compile time, not given approximate semantics:

- No field mutation in this profile (`p.x = ...` belongs to
  [Field Mutation v1](FIELD-MUTATION-V1.md)); `with { .. }` stays a pure
  copy-producing update.
- No collection mutation (no collections exist yet).
- No reference/mutable-borrow semantics and no escaping-store effects; there
  is no shared or aliasing model to reason about.
- No cross-task or concurrency/memory-model claims of any kind.
- No mutation inside contract expressions (`requires`/`ensures` stay pure).

### Copy aggregate reassignment

A `let mut` local may also be replaced whole when its type is:

- a record with at least one field, each a Copy scalar or a variant without
  type parameters whose every payload field is a Copy scalar; or
- a variant whose every payload field is a Copy scalar, including
  payload-free variants, `Option<i64>` and `Result<bool, i64>`.

Generic instances are checked after type substitution. Straight-line code and
loop bodies follow the same rule:

```text
let mut s = State::Idle {};
let mut acc = V { x: 0, y: 0 };
while more(s) {
    s = step(s);
    acc = V { x: acc.y, y: acc.x };
    0
}
```

The assigned value is complete before the store, so it may read the old value
of its own target, and a failure in it leaves no partial store. The store
copies the value: earlier copies, earlier operands, earlier call arguments and
the payload bindings of a `match` on the target keep what they read.

A class whose fields, inherited ones included, are all Copy scalars is replaced
the same way, in straight-line code and in loop bodies:
`counter = counter.bumped(1);`. A loop body may also build it, read its fields
and pass it to or receive it from a function or method. The value must have
exactly the class of the binding (`SPX-U102`).

Classes that hold anything else, nested records, fixed-array fields, record
payloads, owned, borrowed and resource values keep `SPX-U105`. Loop bodies may build and replace the same
records, and `point = point with { x: 1 };` is ordinary there; see
[Bounded While-Loops v1](WHILE-LOOPS-V1.md#copy-records-and-generic-calls).

### Generic functions

The body of a generic function may update `let mut` locals and use `while` and
`for`, also when it uses no collection. A local may have the type of a type
parameter that is passed by value:

```text
fn last<T>(x: T, y: T, n: i64) -> T {
    let mut kept = x;
    for i in 0..n { if i == 1 { kept = y; } }
    kept
}
```

A generic function takes every scalar type for `T`. One whose signature holds
only `T`, `i64`, `bool` and `string` by value, and that uses no collection, also
takes `string` and declared records and variants of plain data, as in
`same<string>("a")`. Such a call uses the function that you get by
writing the type for `T`: a `string` has one owner, so a body that uses `x` after
it moved is refused for that call, at the place in the body, and the help names
the call. A type that needs `own`, such as `Vec<i64>` or a record with a text,
is refused with `SPX-T225`.

A vector of `T` is a parameter `own Vec<T>`, or `borrow Vec<T>` when the function
only reads it; its elements are Copy scalars. The caller keeps a borrowed vector,
and may lend it to two parameters of one call:

```text
fn at_or<T>(items: borrow Vec<T>, index: usize, other: T) -> T {
    if index < vec_len<T>(items) { items[index] } else { other }
}
```

The function has the rules of one written for `borrow Vec<i64>`: it may pass the
vector on as a borrow, and it cannot return, store or change it. Boxes and
iterators of `T` stay `own`.

`for item in items` visits a `Vec<T>` that a name holds, and `items.enumerate()` and
`items.rev()` add the position or run backwards. Each `item` is a `T`.

A function over values of `T`, or over a `Vec<T>`, may use `+`, `-`,
`*`, `/`, `%`, the orderings and negation on `T`. The body is then checked for the
types that calls use: `largest<bool>` with `a > b` is refused with `SPX-T208` at
the operator. Both operands are a `T`; `a > 0` is refused for every call.

Its locals may have any Copy scalar type. Validation checks the generic body,
and then the complete function for each admitted type argument. A guard
`if … { return …; }` before the rest of the body is
[a value of the body](ACYCLIC-GUARD-RETURNS-V1.md) and stays available.

`break`, `continue`, a `return` in a loop or in one arm of the final `if`,
construction of records, field updates and collections with a fixed element
type stay outside generic bodies. A function that passes an owned record,
variant or `Result<T, Bytes>` on may use vectors, boxes and iterators of `T`; one
that passes a `Result<Bytes, T>` on may not, because `T` can be `Bytes` there. A
body that takes a `Result` apart with `?` has no updates. `SPX-T226` names the first such place and the reason, for
example the type of the value; move it into a function without type parameters.

## Diagnostics (family SPX-U1xx)

| Code | Meaning |
| --- | --- |
| `SPX-U101` | Assignment targets an immutable binding (declare it `let mut`). |
| `SPX-U102` | Assigned value type does not exactly match the binding type. |
| `SPX-U103` | `mut` appears outside a local `let` (parameters are immutable). |
| `SPX-U104` | Duplicate `mut` modifier (`let mut mut x`). |
| `SPX-U105` | Target or value is outside the v1 slice (neither a Copy scalar nor an admitted Copy aggregate, or not value-owned), other than the admitted same-owner reopens (`vec_push`, `bytes_set`, the [Owned String Loops v1](OWNED-STRING-LOOPS-V1.md) append `text = string_concat(text, more)`, additive [whole String and vector replacement](STRING-REPLACEMENT-V1.md), and the [String Collections v1](STRING-COLLECTIONS-V1.md) map updates `counts = map_add(counts, key, n)` / `map_set`). |
| `SPX-U106` | Assignment statement inside a contract expression (`requires`/`ensures`). |

Unknown assignment names reuse the established unknown-value diagnostic
(`SPX-T202`); unresolved names during resolution report `SPX-H002`.

## Layer behavior

- **Parser/AST**: statement-level recognition of assignments via a two-token
  lookahead (`Ident` followed by `=`); `Statement::Assign` joins
  `Statement::Let { mutable }`.
- **Canonical formatter**: renders `let mut` and bare-target assignments with
  exact byte budgets; programs without mutation syntax format byte-for-byte
  identically to pre-feature output.
- **HIR**: `ResolvedStatement::Assign` carries the target's original
  `ResolvedBinding`; resolver scopes track per-binding mutability and enforce
  U101/U102/U105 fail-closed before any backend runs. Both the iterative
  resolver and its recursive oracle twin implement identical checks and agree
  on diagnostics.
- **Graph**: `statement_json` emits `"mutable":true` only on `let mut`
  bindings and a new additive `"kind":"assign"` node naming its reused target
  id. Graph schema selection (v10-v14) ignores mutation-only programs, and
  every pinned graph digest for non-mutation programs is unchanged.
- **Cleanup**: straight-line scalar mutation lowers its RHS exactly like an
  initializer and adds no cleanup structure; CleanupPlan v2 output for a
  mutation function equals the initializer-only equivalent structurally
  (asserted modulo function-name prefixes in tests).
- **Native C11**: plain local variables and plain C11 store statements; O0
  and O2 produce identical observable results including checked-arithmetic
  failure statuses. A read of a `let mut` binding whose type is a Copy scalar,
  a record or class made only of such values, or a variant with only Copy
  scalar payloads, is copied into a fresh temporary at its own evaluation
  point. An earlier binary or comparison operand, or an earlier call argument,
  therefore keeps the value it read when a later operand's nested block
  assigns to the same binding. Reads of immutable bindings stay plain aliases,
  and their emitted C is unchanged.
- **Wasm**: the core scalar lane stores with `local.set` after full RHS
  evaluation; i32 overflow detection traps identically for initializer and
  assignment positions. The aggregate lane copies a complete Copy record or
  variant into the binding's existing frame slot.

## Evidence

`tests/language/explicit_mutation.rs` pins canonical round-trips, all six U-family
diagnostics plus statement-only grammar regressions, deterministic Graph JSON
with a byte-exact non-mutation digest pin, CleanupPlan structural equality,
native C11 O0/O2 probes (success values and assigned-overflow failure
statuses), and Node/Wasm equivalence including overflow trapping. Its
`read_order` submodule (`tests/language/explicit_mutation/read_order.rs`)
compares the interpreter, native C11 at O0 and O2, and Core Wasm when a later
operand or argument assigns to a binding that an earlier one read. It covers
every admitted Copy scalar type, a mutated record field, a whole Copy record
argument, lazy `&&` and `||`, and addition overflow selected by the values
that were read, both when the overflow is real and when only a later store
would have caused it.
Its `copy_aggregates` submodule
(`tests/language/explicit_mutation/copy_aggregates.rs`) compares the same
three engines on whole record and variant replacement in straight-line code,
branches, matches and loops, and pins the refused shapes.
`examples/explicit_mutation.spx` exercises the feature under the example
check/fmt gates.

## Non-claims

This tranche does not claim nested or owned aggregate mutation, collection mutation,
reference or mutable-borrow semantics, concurrency or memory-model rules,
cross-task mutation, closures, or any hosted-CI promotion beyond the gates
listed above.

## Design: `xs = f(xs)` for a vector or a record (not implemented)

For a record this works outside a loop and a branch that goes on: the parser gives the
result a name of its own ([a record that changes](LIST-SYNTAX-V1.md#a-record-that-changes)).
The text below holds for a vector, and for a record in a loop.

`xs = grow(xs);` is `SPX-U105` for a `Vec<T>` and for a record that owns a
vector or a text, also outside a loop; inside a loop the call itself is
`SPX-T252` for such a record. A text works today (`t = more(t);`, through
[whole String replacement](STRING-REPLACEMENT-V1.md)), and so does the fresh
name outside a loop (`let ys = grow(xs);`). No accepted form exists in a loop.

The form to admit is the one the language already has in two narrow places,
the same-owner reopen (`values = vec_push<T>(values, v)`) and the owner
renewal of a `{ Bytes, usize }` record in a loop (`cursor = step(cursor)`):
the right side consumes the only generation of the name and returns the next
one, so one generation is live at every point and the assignment drops
nothing.

**Renewal form.** `name = f(a1, …, an);` where
- `name` is a mutable local that owns a `Vec<T>` of an admitted element, or a
  record of this file whose fields are Copy scalars, `string`, `Bytes` or such
  vectors;
- `f` is a function of the file, not generic, whose result type is the type of
  `name`;
- exactly one argument is the bare `name`, for an `own` parameter of that
  type; no other argument mentions `name`;
- inside a loop `f` has only the effects that loop calls admit today.

A value that does not consume `name` (`xs = make();`) is a replacement, not a
renewal: the old generation must be dropped first. That is the second step
and follows whole String replacement; it is not needed for the reported
programs.

**Where it is decided.**
1. Verifier: `owned_reopen` in `source_verify/iterative/blocks.rs`, beside
   `admits_record_owner_renewal`, which already has this shape for one record
   and only for `loop_depth != 0`. One predicate for the form, used at any
   depth. The oracle (`source_verify/oracle.rs`) gets the same predicate.
2. Loop admission: the call `f(name)` in a loop body is refused as a call
   that takes an outer owner (`SPX-T252`). The renewal statement is the
   exception that the reopen forms already are (`loop_calls.rs`,
   `while_rules.rs`, `oracle/while_oracle.rs`, `hir/validation/iterator_loops.rs`).
3. HIR: `reject_reassignment` in `hir/resolve_vec_call.rs` (`record_owner_renewal`
   widened to the form), the two sites in `hir/validation.rs` through
   `owner_renewal::assignment_is_admitted`, and the witness copy in
   `validation/owned_iterative_oracle`.
4. Cleanup plan: the assignment is a move out followed by an initialization
   of the same slot. Outside a loop the builder has both steps already
   (a moved owner is not dropped; a `let` initializes). What is new is the
   pair on one slot: `build/renewal.rs` and `renewal_profile/ordinary`
   (`vector.rs` for vectors, `record_presence` for records) must record the
   slot as live again after the statement, on every path, and the replay
   (`replay/path_join.rs`) must accept the same history. In a loop the slot
   is an outer owner that is live at the head and at the end of every pass,
   which is the invariant the vector reopen keeps today.
5. Engines: the interpreter assigns a moved slot (as for the reopen). Native
   sets the slot and its `_live` flag after the call returns, with no release
   of the old value. Wasm does the same with its owner table; for records
   that own vectors the aggregate gates (`wasm/aggregate/target_gates.rs`)
   decide per shape and may keep a named refusal at web build.

**Refused, with the reason.** `name` used in another argument (two uses of
one generation), a borrow of `name` alive across the statement (`SPX-T265`,
as today), a generic or imported `f`, a field target (`p.items = f(p.items)`).

**Size.** One predicate in three verifier files and four HIR files, about 150
lines with the oracle copies; the plan change is the uncertain part, an
estimated 150 to 300 lines in the builder, the ordinary profile and the
replay, and it needs build rounds: a wrong history shows as `SPX-H006` at
resolution or as a double release under Guard Malloc, not in the verifier.
Tests: the reported programs for `Vec<i64>`, `Vec<string>` and a record with
a vector and a text, each outside and inside `while` and `for`, with an early
exit between two renewals, on three engines; refusals for the four shapes
above.

