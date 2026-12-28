# Ordinary Vec Loop Renewal v1

Audience: language, ownership, cleanup, and backend contributors.

Status: implemented additive private profile with focused local interpreter, native O0/O2, Core Wasm and hostile-replay evidence.

Audience: compiler contributors maintaining vector ownership and loop cleanup plans.

This profile admits same-cell renewal of a mutable concrete admitted `Vec<T>`
inside an ordinary `while` body, including updates inside its `if` branches.
An untouched second owner no longer changes whether that exact update is
admitted. It uses the existing Vec operations and status domains; it adds no
source syntax, prelude operations, ABI, allocation authority, or capacity.

## Exact admission

`T` is an existing admitted scalar, independently authenticated Copy record,
or existing owned-leaf collection element (`string` or the admitted flat record
with owned String/Bytes leaves). The older owned-record collection family also
retains its independently admitted operation surface. This composition adds no
new element layout or operation admission.
The destination is a whole local declared with `let mut`; its type and owned
mode equal the right-hand side. The RHS is a direct compiler-owned
`vec_push<T>`, `vec_set<T>`, `vec_clear<T>`, or `vec_reserve_exact<T>` call with
exact arity and explicit concrete type argument. Argument zero is the same
whole owned binding, without projections. Other arguments have the operation's
exact types and ownership modes: owned elements stage and transfer at the
existing call commit boundary; Copy elements remain values. Only operations
independently admitted for the element family can select renewal. User calls,
wrapper instances, different source owners, arbitrary RHS blocks, and projected assignments do not select
this profile. Existing source/HIR type, effect, loan and loop checks still apply.

```spx
module ordinary_vec_renewal;
@id("ordinary.main") fn main()->i64 {
    let mut values = vec_with_capacity<i64>(2usize);
    let mut unused = vec_with_capacity<i64>(1usize);
    let mut index = 0;
    while index < 2 {
        values = vec_push<i64>(values, index);
        index = index + 1;
        0
    }
    if vec_len<i64>(values) == 2usize && vec_len<i64>(unused) == 0usize { 7 } else { 0 }
}
```

The authenticated consuming `for own` lowering is excluded. Its conditional
[Owning Iterator Renewal v1](OWNING-ITERATOR-RENEWAL-V1.md) selects its frozen
CleanupPlan v12/Graph v40 protocol. An ordinary nested `while` has its own
context; consuming traversal itself does not gain unconditional renewal.

## Updates on one path outside loops

The same exact update may also run on one path only, outside every loop: in a
branch of `if`, an arm of `match`, or the right side of `&&` or `||`. There is
no `else` to write:

```spx
module branch_vec_renewal;
@id("branch.main") fn main()->i64 {
    let mut values = vec_with_capacity<i64>(2usize);
    let name = "ab";
    if string_len(name) == 2 {
        values = vec_push<i64>(values, 7);
    }
    if vec_len<i64>(values) == 1usize { 7 } else { 0 }
}
```

Without a reservation the update would move its owner to the end of the history
on that path only. The two paths then disagree exactly when another owner was
initialized after the vector: declared or assigned later in an enclosing block,
or bound by an enclosing consuming match arm. Text that a condition or an
earlier statement read counts too, because its copy lives until the scope ends:
`if word == "ab" { values[0] = 7; }`. So does the key that a map or a set reads.
A renewed update and a whole replacement, `values = other;`, keep the vector's
place, so an owner that was behind it stays behind it. Where every path puts the
vector last, moves it away or leaves the function, no update is selected. Only such an update is selected; every
other one keeps its earlier plan and Graph schema. An owner that exists only as
an unnamed operand of an unfinished call is not counted; name it first.

The proof below is unchanged. The site classifier supplies no order: the
constructor and the replay each reserve, renew and join, and compare exact
histories. A move on one path is no renewal and stays refused where the owner is
used afterwards.

## Canonical proof

An affected function selects `semaprax.cleanup-plan.v15`. Before evaluating the
RHS, `ReserveRenewal(at, binding)` reserves its one live Vec leaf's position in
canonical initialization history. Arguments stage left to right and transfer
together at the existing commit boundary. `Renew(at, source, destination)`
transfers the successful replacement back to that position. Unrelated live
owners must retain their exact history. Owners that the new value created and
that are still live, such as the copy in `vec_push<i64>(sizes,
string_len(name))`, follow in creation order, so an exit releases them before
the vector. That is admitted only when the vector owns all it reaches: scalars,
`Bytes`, `string`, scalar rows, and records of those. Such a value cannot refer
to another owner, and text moved into it is no longer a live owner of its own.
The constructor and both replay paths check this; neither constructor nor replay sorts
or repairs a vector. A branch that skips the update retains the same history.
Zero iterations execute no update.

For an admitted owned-element RHS, the constructor and independent replay
retain private original-to-staged leaf provenance. Staging leaves the reserved
history unchanged. Only the ordinary atomic call commit debits the exact
consumed RHS owner leaves; the renewed Vec's original position remains reserved.
The final equality still compares every surviving unrelated owner in exact
order. A failing later argument keeps earlier staged owners live for ordinary
failure cleanup. This private bookkeeping adds no serialized proof field,
profile, physical finalizer, or downstream history repair.

Failure cancels the reservation without resurrecting the old owner. Existing
staged/committed ownership and failure cleanup settle the actual live values
once, preserving the selected Vec status (1 capacity, 2 index, 3 allocation).
Postconditions, non-result cleanup, and result publication retain their existing
order. Reservations and history materialization use the existing replay budget;
that budget measures charged replay units, not peak heap allocation. Existing
source, loan, call-depth, Vec capacity and runtime authority limits remain fixed.

Construction and independent replay each derive sites from checked HIR,
including the mutable declaration and exact intrinsic argument place.
Reservations, successful transfers, destination identity and schema selection
are independently authenticated. Missing reservation, ordinary-transfer
substitution, wrong source/destination or schema downgrade fails `SPX-H006`.

## Graph and backend boundary

Affected modules select Graph v66. The final wrapper preserves every preceding
admitted projection and appends `vec_loop_renewal`, with schema
`semaprax.vec-loop-renewal.v1` and ordered `updates` entries containing
`function`, RHS expression `at`, and destination `binding`. These are structural
site metadata; cleanup-plan vectors keep canonical runtime order. Earlier graph
composition refusals remain closed. Programs without an ordinary renewal keep
their previously selected schemas and bytes. Prelude and LoanPlan versions do
not change. Trace-path certificate v1 refuses the new loop cleanup schema.

Interpreter, native C11 and Core Wasm consume the already validated renewal
transitions; this profile grants no backend exception. The owning executable
gates are `owned_data::vec_loop_renewal` (source/canonical graph, interpreter,
native O0/O2 and repeated Wasm settlement) and library
`cleanup_plan::replay::renewal::tests` (v15 hostile proofs and frozen v12 control).
The same owner covers one-path updates outside loops and the plans they leave
alone. They cover untouched versus updated secondary owners, conditional and skipped
updates, all four operations and failure settlement. Those focused gates pass locally; this evidence does not claim hosted cross-target execution.

The owned-element composition adds regression definitions in
`hir::vec_loop_renewal::tests` for two live vector cells, conditional updates,
body-scoped String temporaries, exact argument modes and forged renewal proofs.
These new definitions have not been executed as part of the implementation batch.
Loop refusal diagnostics retain their stable code and message prefix, then
identify the declaration, condition and body expression (each capped at 160
Unicode scalars) without exposing a full ownership inventory.

## Additive consuming owned-record composition

The separate [consuming owned-record renewal v1](CONSUMING-OWNED-RECORD-VEC-RENEWAL-V1.md)
reuses this reservation protocol only after independent exact iterator and
owned-record authority checks. Its selective Graph v79 does not broaden the
frozen ordinary collector or change canonical cleanup ordering.
