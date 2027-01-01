# Scalar Snapshot Closures v1

Status: implemented private Copy-scalar snapshot profile; **HOSTED GREEN** under
the [v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md), including its admitted
Graph v37, SemanticProgram v5/ProgramRoot and interpreter/C11/Core-Wasm corpus.
Public callable ABI and owning captures remain separate. The additive
[Synchronous Borrowed Text Closures v1](CLOSURES-BORROWED-V1.md) owns the
parameter-rooted, nonescaping borrowed-text exception to scalar snapshots.

Audience: language users, compiler contributors, backend implementers, and
workspace-service authors.

This additive LANG-07 profile adds anonymous functions that capture scalar
snapshots to Function Values v1/v2. It is not a general owning-closure ABI.

## Syntax and eligibility

```semaprax
module example.closures;
@id("example.main") fn main()->i64 {
    let mut offset = 2;
    let callback = fn(value:i64)->i64 { value + offset };
    offset = 100;
    callback(40)
}
```

The result is 42: construction snapshots `offset` before the later assignment.
Parameters and result are explicitly typed. Zero through eight parameters and
zero through eight captures are admitted. Every parameter, result and capture
is one of `i64`, `i32`, `u8`, `usize`, `char`, `f32`, `f64`, or `bool`.

Free lexical values become captures; parameter and local bindings shadow outer
names normally. Captures and parameters are immutable inside the body. A mutable
outer binding is read once at construction, so later outer mutation does not
change the captured snapshot. Owning values, borrowed views, resource fields,
and projected capture places are excluded. One function value can be captured
under the rules for [captured callables](#captured-callables). Capture
expressions are not authored: each is exactly one unprojected place read.

An immutable local alias can name the target of an ordinary direct call.
For example, after `let op = inc;`, the body of
`let f = fn(x: i64) -> i64 { op(x) + offset };` calls the checked
`inc` declaration and snapshots only `offset`. The source keeps the alias.
The closure graph records the target identity. A returned closure needs
no reference to the creator's frame.

This resolution applies to a top-level local initializer or final closure
expression in a nongeneric function. The earlier alias must be an
unannotated, immutable local bound directly to one explicitly identified,
pure scalar function. Both names must be unambiguous. Nested closures,
a mutable alias, shadowing and a target chosen at runtime do not qualify.
They use a [captured callable](#captured-callables) where that is admitted.
The original binding is still checked. Ordinary call and cycle checks
apply to the resolved body. The [composition regression](../scripts/test-closure-composition.py)
checks aliases, returned closures and snapshots.

The body admits scalar literals, local bindings and mutation, ordinary scalar
operators, conditionals, bounded while loops, and calls to eligible ordinary
local scalar functions. Body-local owning allocations, nested anonymous
closures and generic calls remain closed. Anonymous closures within generic
templates and closure creation inside while bodies are separately specified by
the additive [Closures v2 profile](CLOSURES-V2.md). Body analysis is bounded
at 4,096 nodes. Unsupported source profiles use `SPX-T288`.

A closure has the same `fn(T0,...) -> R` signature as a compatible named function.
It may be copied, selected, passed to private helpers, returned from private
helpers, or supplied to existing generic collection callback parameters.
No function-valued public boundary, captured environment ownership, capture
mutation, escaping borrow, or implicit ambient capability is introduced.

## Captured callables

Seven [focused tests](../tests/language/function_values/composed_closures.rs)
passed locally on macOS arm64. They cover the interpreter, Clang at both
`-O0` and `-O2`, Node WebAssembly, graph metadata and refused escapes.
The release evidence above predates callable captures.

A closure body can call one outer binding of a scalar function type, such as a
callback parameter or the result of a branch:

```semaprax
module example.composed;
@id("example.scaled") fn scaled(factor:i64)->fn(i64)->i64 {
    fn(value:i64)->i64 { value * factor }
}
@id("example.compose") fn compose(op:fn(i64)->i64, offset:i64)->fn(i64)->i64 {
    fn(value:i64)->i64 { op(value) + offset }
}
@id("example.main") fn main()->i64 {
    let composed = compose(scaled(4), 2);
    composed(10)
}
```

The result is 42. Construction copies the selected target and its own
environment, so the closure can be copied and returned from a private helper.
No cell points into the frame of the creator.

The carrier keeps its eight cells, and scalar-only closures keep their layout.
Scalar snapshots fill the first cells in capture order. The callable follows
them with one cell for its target and then its own environment. A composed
closure can itself be captured while the total fits:

- cells = scalar snapshots + 1 + the largest environment any possible target needs;
- more than eight cells is `SPX-H006`, as is a closure whose environment can
  contain itself.

A whole-program flow over bindings, arguments, results and branches finds the
possible targets of each capture. It is independent of control-flow order. HIR
validation recomputes it and checks each target's signature. The same targets
are the call edges of the body for cycle checks and Wasm stack bounds, and they
are its `candidate_targets` in the graph.

Limits:

- One callable for each closure, which the body can only call. Reading it as a
  value or writing a closure inside the body is `SPX-T288`.
- No captured callable in a generic function, and no capture of an owning,
  mutable, affine or borrowed-text callable.
- A callable from an expression the flow does not know, or with no authenticated target, is refused. The flow has a 1,000,000-step bound.
- Native C stores callable pointers by copying their object representation. It refuses to compile on a platform where one function pointer does not fit in a 64-bit cell.
- The project link inventory reports the target inside the body as unknown.

The [composed closure regression](../tests/language/function_values/composed_closures.rs)
covers the interpreter, native O0/O2, WebAssembly and forged metadata.

## Identity and independent replay

HIR retains `Closure { parameters, captures, body }`. Each capture binds one
private body parameter to an outer scalar snapshot. Captures follow outer
`ValueId` order with no duplicates/unused slots. The callable ID derives from
the creation expression under `semaprax.closure.v1`; collisions fail. It is not
an authored persistent declaration or backend address.

Capture values have expression identities `.capture.N` under the creation site.
The body uses its own derived function execution identity and the ordinary
`body` root path. Capture parameters precede explicit parameters in that private
function product. HIR independently checks exact types, scalar ownership,
outer availability, capture order, parameter identities, and all body expression
identities. Captures cannot be replaced with an effectful or failing expression.
The combined callable target universe is bounded at 256 entries.

## Creation and invocation

Creation reads scalar snapshots into a Copy carrier. It does not run the body,
its contracts, allocate an owning environment, or evaluate a body call; it has
ordinary atomic Copy cleanup. Ownership/runtime traversals visit captures only,
while semantic queries retain the body and dependencies separately.

Invocation evaluates the callable and then each argument once in left-to-right
order. The compiler derives a separate private function product for the body,
including ordinary loan, failure, and cleanup plans. Backends consume that
checked product rather than executing the body in the creator's cleanup scope.
Checked arithmetic and called-function failures remain sticky. Resource usage
and conservative cycle checks include the callable body at invocation, without
charging or executing it at construction.

Closure-bearing programs use a bounded environment carrier with one target
identity projection and eight scalar storage cells. Cells preserve exact scalar
bits and have target-declared types. Native/Wasm representations are projections;
source and graph identities do not depend on addresses or table positions.
Programs without closures retain their prior named-function representation.

## Evidence required for promotion

The implemented corpus covers snapshot timing, parameter shadowing, private
return/escape, all eight Copy scalar capture types, AST/HIR carrier replay,
Graph v37, SemanticProgram v5/ProgramRoot replay, and repeated generic
map/filter/fold execution with an explicit Core-Wasm Vec host settlement
inventory. Its current release evidence is hosted green; prior local observations
remain historical witnesses. Generic-template and loop construction belong to
the implemented v2 profile. This profile does not admit owning captures or public
callable signatures.

Focused checks must cover snapshot timing, scalar captures, parameter shadowing,
zero/eight captures and first-over-limit rejection, capture/body identity
mutation, copying/selecting/returning closures, generic map/filter/fold callbacks,
and repeated interpreter/native/Wasm success and checked failure. Source/graph
round trips and replay must retain both creation facts and the independently
checked private body. A source or HIR ownership rejection is not replaceable by
a backend failure.
