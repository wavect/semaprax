# Named scalar refinements v1

Status: Implemented for scalar parameters and results of ordinary top-level, non-generic functions.

Audience: Language users, agent authors and compiler contributors.

A refinement puts a shared condition on function inputs and results.

```text
type Percent = i64 where self >= 0 && self <= 100;

fn add(a: Percent, b: Percent) -> Percent
    requires a <= b
{
    a + b
}
```

The predicate receives the scalar as `self` and returns a Boolean. Each use in
a function signature contributes one ordinary contract call. For `add` the
checker evaluates `Percent(a)`, `Percent(b)`, then the explicit `a <= b`.
After a successful body it checks `Percent(result)` before any explicit
postconditions. The result remains provisional until those checks pass.
Thus `add(0, 101)` fails a precondition and `add(50, 51)` fails a
postcondition. The diagnostic identifies `Percent` in both cases.

## Scope

- A declaration is file-local. Use a fresh uppercase name and a base of
  `i64`, `i32`, `usize`, `u8`, `char`, `bool`, `f32` or `f64`.
  Write a semicolon after the condition. A declaration before the next
  function or at end of file may omit it. The predicate must be pure.
- Direct parameters and results of ordinary top-level, non-generic functions
  can use a refinement declared anywhere in the file. The base scalar keeps
  its representation, operators, and overflow behavior. The condition runs
  at the function boundary. Intermediate expressions may leave the range.
- This profile does not introduce refined fields, local types, generic
  arguments, method signatures, imported aliases or a new ABI.
- The predicate is a function in the semantic graph. An `@id` immediately
  before the declaration identifies that function. The checked graph shows
  calls in `requires` and `ensures`. Canonical source keeps the declaration,
  uses the refinement names and omits the corresponding implicit calls.
- `properties` samples the base scalar, filters inputs through the same
  preconditions and checks the result predicate. The interpreter, native
  emitter and Core Wasm use their existing contract paths.

The focused selector is `language` with `printing_web::refinements`. It covers
formatting and graph round trips, both failure phases, sampled obligations,
and malformed, repeated or non-scalar declarations (`SPX-P104`).
