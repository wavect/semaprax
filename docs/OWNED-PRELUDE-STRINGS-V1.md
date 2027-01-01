# Owned Prelude Strings v1

Status: implemented with focused local source, graph, interpreter, native C11
and Core Wasm evidence; no hosted run and no public ABI.

Audience: language users, agent authors, and compiler contributors.

A function can return an error message, or text that may be absent:

```semaprax
module example.parse;

@id("example.parse")
fn parse_positive(value: i64) -> Result<i64, string>
{
    if value > 0 { Ok(value) } else { Err(string_concat("bad ", string_from_i64(value))) }
}

@id("example.double")
fn double(value: i64) -> Result<i64, string>
{
    let checked = parse_positive(value)?;
    Ok(checked * 2)
}

@id("example.describe")
fn describe(value: i64) -> string
{
    match own double(value) { Ok(number) => string_from_i64(number), Err(message) => message, }
}

@id("app.main")
fn main() -> i64
{
    string_len(describe(0))
}
```

## Admitted types

- `Option<string>`
- `Result<string, string>`
- `Result<T, string>` and `Result<string, T>`, where `T` is `i64`, `i32`, `u8`,
  `usize`, `char`, `f32`, `f64` or `bool`

The list is closed. These are the compiler-owned `Option` and `Result`; no
other generic type gains a `string` argument.

## What they can do

- Construct them, also with [short constructors](PRELUDE-SHORTHAND-V1.md), bind
  them with `let`, and return them from functions.
- Pass them as `own` or `borrow` parameters. A parameter without a mode is
  refused with `SPX-T263`.
- A plain `match` or `if let` over a value that the file declares as owned is
  [`match own`](PATTERN-SUGAR-V1.md#rules).
- `match own` consumes the value and moves the payload into the arm. The arm may
  use it, ignore it, or return it. All arms yield one Copy scalar type, `string`,
  or one admitted type from the list above.
- `match borrow` reads a named value and keeps it alive. Its arms yield a Copy
  scalar.
- Postfix `?` accepts an admitted `Result` in a function that returns an
  admitted `Result` with the same error type. The success type may change only
  when the error is `string`. No other owned value may be live across `?`
  (`SPX-T218`). A `?` that yields a scalar with a scalar error, in a function whose
  result owns data, is written as [its two arms](PATTERN-SUGAR-V1.md) instead and
  has neither limit.
- An unused value is dropped at the end of its scope.
- [Loop bodies](OWNED-STRING-LOOPS-V2.md#variants-that-own-a-string) may construct,
  receive and consume them, and a declared variant that owns a `string` as
  well. The value belongs to the iteration, which releases what no arm took at
  its end and at `continue`, `break` and `return`. `match borrow` may also
  read a value made before the loop.

## Reading the result in a postcondition

Status: implemented in source; the engine tests below have not run yet.

A postcondition of a function that returns `Option<string>` can read the
result before the caller receives it:

```semaprax
module example.label;

@id("example.label")
fn label(present: bool) -> Option<string>
    ensures match borrow result { Some(text) => present && text == "é", None => !present, }
{
    if present { Some("é") } else { None }
}

@id("app.main")
fn main() -> i64
{
    match own label(true) { Some(text) => string_len(text), None => 0, }
}
```

The function keeps the value while its postconditions run. Each arm holds a
shared loan on `result`, which the graph lists as `match_borrow`. Several
clauses may read the result, and a clause may lend it to a function with a
`borrow Option<string>` parameter. If a clause is false or an arm fails, the
function releases the value once and the caller receives only the first failure.

| Postcondition | Refusal |
| --- | --- |
| `match own result`, or passing `result` to an `own` parameter | `SPX-O105` |
| Passing the borrowed text to a parameter that takes ownership | `SPX-O102` |
| Assigning to the borrowed text | `SPX-U106` |
| Returning the borrowed text from the arm | `SPX-T216` |
| `match borrow result` on a `Result` with a `string`, a declared variant or a record | `SPX-O117` |

## Cleanup

These types use the conditional-case cleanup of
[Generic Owned Result v1](GENERIC-OWNED-RESULT-V1.md) and the `core.string.drop`
lifecycle of [Owned String Variants v1](OWNED-STRING-VARIANTS-V1.md). A `string`
payload has one owner. Construction, binding, matching, propagation and return
move it; scope exit, a failed argument, a failed arm and a failed postcondition
release it once. The plan replay derives the same facts without reading the
builder's classifier.

## Outside this profile

| Shape | Refusal |
| --- | --- |
| Records outside [Prelude Shorthand](PRELUDE-SHORTHAND-V1.md#a-record-in-an-option-or-a-result), nested `Option`/`Result` or `Bytes` beside `string` as an argument | `SPX-T223`, `SPX-T268` |
| Generic functions over `Result<T, string>` | `SPX-T224` |
| Fields of classes, variants and generic records; other records store them ([Owned String Records v1](OWNED-STRING-RECORDS-V1.md#owning-outcomes-in-a-field)) | `SPX-T234`, `SPX-T215`, `SPX-T223` |
| `Vec`, `Box` and map elements | the collection's own code |
| `?` inside loop bodies, and an own match in a loop body of a value made before the loop | `SPX-T252` |
| Replacing a `let mut` value | `SPX-U105` |
| `_` arms and guards in `match own` or `match borrow` | `SPX-O117`, `SPX-T254` |
| `?` on `Option<string>` | `SPX-T218` |
| Consuming a value in only one branch of an `if` or `match` | `SPX-H006` |
| Signatures of Project functions | `SPX-G172`, `SPX-G174` |

For another payload, declare a variant with one case per outcome.

## Design: `?` beside a live owner (not implemented)

`let text = read(); let n = parse(text)?;` with `text` still live is
`SPX-T218`. This section records why, and what lifting it needs. It was
written from the code without a build; treat every step as unverified.

**Why it is refused.** The plan builder records each early exit of `?` as a
pending residual (`PendingTryResidual` in `src/cleanup_plan/build.rs`) and
joins the residuals with the normal end at one epilogue. A Copy residual
carries no finalizers: `check_copy_try_exits` in
`src/cleanup_plan/build/owned_try.rs` requires an empty `live_order`, no
conditional variant and no renewal where the residual starts, and reports
`SPX-T218` otherwise. An owned residual (`merge_owned_try_residual_states`)
admits exactly one conditional variant, the provisional result. The source
verifier repeats the rule so that the refusal arrives at `check`
(`src/source_verify/iterative/calls.rs`, "`?` with a live resource binding").
Writing the same exit by hand, `match own parse(a) { Ok(k) => k, Err(e) => {
return Err(e); }, }` beside a live owner, stops with `SPX-H006` "owning
variant match result is not an exact generic template", so the gap is in the
plan and not only in the verifier.

**What the plan needs on the early exit.** The residual block must release
every owner that is live where the `?` stands, in the canonical order (the
reverse of `live_order`, conditional variants by their case, a pending renewal
by its reservation), before it stages the function result. An early `return`
already does this: the lexical exit machinery in
`src/cleanup_plan/build/lexical_control.rs` emits that finalizer chain for
each region the exit leaves. The proposed lowering treats the residual as
such an exit to the function root:

1. In `finish_owned_try` and its Copy twin, after the residual stages the
   error (Copy: `StageCopyResult`; owned: the move into the provisional
   result), run the exit finalizers for `residual.state` from the region of
   the `?` to the root, and store the state that remains (empty, or only the
   provisional result) in the pending residual.
2. `check_copy_try_exits` and `merge_owned_try_residual_states` keep their
   checks; they now see the settled state. The resource case ("a function
   that holds a resource") stays refused.
3. `settles_before_ensures` stays as it is: locals settle before `ensures`
   on both paths.
4. The replay derives the same chain from the residual's region and live
   set, as it does for `return`.
5. The source verifier and the HIR validators drop the live-owner condition
   for the owner kinds the lexical exit already settles (`string`, `Bytes`,
   `Vec`, maps, owned records), and keep it for resources.
6. Engines: the interpreter runs plan transitions and needs no new case if
   the residual uses the existing transition kinds. The native emitter and
   the Wasm emitter each emit a jump to the shared epilogue for a residual;
   both need the finalizer lines before that jump, from the same plan
   lookup that `return` uses.

**What needs a build.** Steps 1 and 4 change which blocks and edges a plan
holds, so the plan schema version, the replay and the plan goldens move
together; none of that can be checked by reading. Failure injection belongs
at each allocation between the owner's creation and the `?`.

**`?` in a loop body** (`SPX-T252`) is the same exit from inside a loop
region. It follows once the exit above exists, with the per-iteration
region added to the chain, as for `return` in a loop.

## Engines

The interpreter, native C11, the default Web package and
`--profile text-toolkit-v1` run every admitted shape. The older String profiles
(`internal-strings-v1`, `string-replacement-v1`, `general-loop-match-v1`) keep
their closed scope and refuse these types with `SPX-W111`. Layouts are internal
and may change.

## Evidence

`cargo test --locked -p semaprax --test language -- owned_prelude_strings` runs
one program on all four routes, including failures in an arm, an argument and a
postcondition. The native probe aborts on a second or foreign free and requires
zero live allocations after each call at `-O0` and `-O2`. The Web ledger must be
empty after each of 32 entries, and the text toolkit arena must settle after
each call.

`cargo test --locked -p semaprax --test language -- owned_postcondition_results`
covers postconditions that borrow the result on the same four routes: `None`,
`Some("")`, multibyte text, a wrong tag, a wrong payload of equal length, an
early `return`, a failing arm and a sticky first failure. It also checks the
graph loans, the canonical round trip and the refusals above.
