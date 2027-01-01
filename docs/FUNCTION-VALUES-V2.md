# Function Values v2: generic collection callbacks

Status: implemented private callback profile; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md).

Audience: language users, compiler contributors, collection-adapter authors,
and backend implementers.

This profile supports reusable collection adapters. It adds no iterator objects,
consuming `next`, captures, or public callable ABI. The implemented iterator and
scalar-closure features keep their separate contracts; they do not change this
callback profile.

## Scoped callable signature

[Generic Iterator Operations v1](GENERIC-ITERATOR-OPERATIONS-V1.md#checked-signatures)
also admits two independently substituted Copy scalar parameters for
collection helpers such as `std.list.map_to` and `std.list.fold_into`.

The original private, single-parameter compiler collection profile may receive
value parameters of type `fn(T) -> T`, `fn(T) -> bool`, or another signature of
zero through eight scalar leaves. Each leaf is an existing Copy scalar or the
same declaration's sole type parameter. The function must otherwise satisfy the
existing `Box<T>`/`Vec<T>` collection profile. Callable return slots and callable
generic argument substitutions remain closed.

Each concrete substitution checks the exact scalar callable signature from
Function Values v1 independently. A reference must identify a monomorphic,
effect-free local declaration; generic target references remain unsupported.
These callables carry no environment or owner. A call evaluates its arguments
once, left to right, and propagates the target's ordinary checked failures.

## Reusable adapters

A private `map<T>(own Vec<T>, fn(T)->T)->Vec<T>` can snapshot length, allocate one
bounded output vector, and call the callback once per element in ascending index
order. `filter<T>(own Vec<T>, fn(T)->bool)->Vec<T>` preserves accepted order.
`fold<T>(own Vec<T>, T, fn(T,T)->T)->T` threads an accumulator from left to right.
These are ordinary source functions assembled from existing vector operations,
not new intrinsic names or authenticated standard-library aliases.

The collection template profile additionally preserves mutable local assignment
and bounded `while` statements through generic materialization. Template replay
checks exact scoped types, statement paths and target identities. Each concrete
instance then undergoes ordinary HIR, loop, ownership, cleanup and backend checks.
A failed callback retains its status and settles input/output owners using the
existing canonical cleanup plan. Empty input executes no callback.

## Projections and boundaries

Canonical source retains authored function types and generic calls. Materialized
HIR retains genuine invocation operands and exact concrete signatures; Graph v36
includes the generic instance and compatible callable target facts together.
Unmaterialized callable templates also select Graph v36. The runtime target
universe scans ordinary functions and materialized instance bodies, returning
only monomorphic reference targets; a template is not an additional executable
instance. Candidate cycle replay uses exact instance identities.
Native uses typed context/status/output function pointers. The Wasm aggregate
lane uses its existing status/output-pointer ABI in the indirect-call table and
snapshots the callable and each argument before evaluating the next operand.
No new prelude operation, host import, vector layout, public descriptor,
or workspace export is introduced. Function Values v1 programs retain their
existing representation.

Focused language evidence lives in `function_values_generic`; all-scalar adapter
execution and ownership settlement belong to the owned-data generic collection
harness. Success, empty input, callback failure and hostile template mutation
have hosted-green release evidence. Native allocation accounting and Wasm
generation tracking require zero live owners after repeated success and callback
failure. Earlier local executions retain their original scope.

Public package use and general iterator interfaces remain unfinished. Scalar
captures and generic/loop closure construction are implemented in
[Closures v1](CLOSURES-V1.md) and [v2](CLOSURES-V2.md); consuming traversal
and generic iterator operations likewise have their own versioned profiles.

SemanticProgram v4 also retains checked source graphs for unused generic
callback templates omitted from executable reachability. Its focused workspace
check covers exact replay and comment-only semantic stability; the
[canonical workspace contract](CANONICAL-SEMANTIC-WORKSPACE-REVISION-V1.md) owns
that additive projection. It grants no runtime reachability or authority.

## Static Option callbacks

This addition has local evidence in [the callback regression](../scripts/test-option-callbacks.py).
It is outside the earlier collection release baseline.

The [bundled definitions](../std/option/src/option.spx) are ordinary source.
Their two-argument templates take an Option by value and a function. Admission
requires an exact unguarded two-arm match, no extra statements, effects or
contracts, and distinct bindings. The empty arm returns an empty Option.
The present arm calls the callback on the payload exactly once and either
wraps its result, returns its Option result directly, or selects the original
payload or an empty Option using the predicate. Names and IDs alone never
authorize this transformation.

A direct call selects one explicitly identified monomorphic pure function
with one by-value Copy scalar argument. The map result is a Copy scalar,
flat map returns an Option of a Copy scalar and a predicate returns bool.
The signature supplies all adapter type arguments. Any written types must
agree. Captured closures, computed targets and ambiguous or shadowed targets
are outside this profile. Invalid target selection reports `SPX-T287`.

Each distinct template and target pair produces one ordinary checked
function in the private program, with an identity of the form
`template#option[target]`. The limit is 64 pairs and 1 MiB of cumulative
template source per program. The source graph records the sorted bindings
under `option_instances` when present. Formatting retains the templates.
No target gains an indirect Option-return ABI.
