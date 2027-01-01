# Bounded While-Loops v1

Audience: language users, tool authors, and compiler contributors.

Status: Partial — v1 adds statement-level `while` loops over an explicitly
admitted Copy-scalar profile. Indexed Byte Loop v2 additively admits one exact
cleanup-inert `byte_get`/`Option<u8>` read profile. The broader control-flow
row of [COMPLETION-MATRIX.md](COMPLETION-MATRIX.md) remains Partial.

## Objective

Earlier SEMAPRAX expressed iteration through recursion. This tranche adds
bounded loops without changing cleanup, ownership, or backend rules:

```text
while <condition> { <body> }
```

`while` is a **statement** form inside blocks, exactly like `let`, assignment,
and `unsafe` boundaries. It produces no value; statements never do.

## Syntax and canonical form

The condition excludes record literals exactly like `if` conditions. The body
is an ordinary block whose final value the loop discards. A body may omit that
value, which normalizes to `0` ([Range For v1](RANGE-FOR-V1.md)):

```text
while remaining > 0 {
    total = total + remaining % 10;
    remaining = remaining / 10;
    remaining > 0
}
```

The canonical formatter renders the header inline (`while <cond> {`) and the
multi-line body with standard indentation; nested single-line projections use
the same spelling. Programs without while syntax format byte-for-byte
identically to pre-feature output.

## Semantics

1. The condition must be exactly `bool` (`SPX-T251`); it re-evaluates before
   every iteration.
2. The body executes zero or more times. Evaluation stays strictly
   left-to-right; lazy `&&`/`||` operands still evaluate only when required.
3. Checked-arithmetic and propagated-call failures inside the condition or
   body select their exact normalized status at the failing expression and
   propagate out of the enclosing function immediately — identically to the
   same expression unrolled. Failure selection stays sticky and
   poison-preserving; no loop construct can replace or clear a status.
4. There are no `break` or `continue` forms in v1, and termination is NOT
   statically proven. Compiled programs loop natively (C11 `for (;;)`,
   Wasm `block`/`loop`/`br_if`); interpreted programs run under the existing
   fuel budget and fail closed with the existing exhausted-budget outcome.

## Invariants

`invariant <bool>` after the condition states what holds before the loop and after
every pass. Several are allowed, before or after one
[`decreases`](PROPERTY-TESTS-V1.md#decreases-clauses), and `loop` takes both:

```semaprax
module demo.invariant;

@id("demo.sum")
fn sum(n: i64) -> i64
    requires n >= 0 && n <= 1000
    ensures result == n * (n - 1) / 2
{
    let mut i = 0;
    let mut s = 0;
    while i < n
        invariant s == i * (i - 1) / 2
        invariant i <= n
        decreases n - i
    {
        s += i;
        i += 1;
    }
    s
}

@id("app.main")
fn main() -> i64
{
    sum(5)
}
```

- The clauses are checked in front of the loop and after each pass, also one that
  `continue` ended, on every engine. `break` and `return` leave without a check.
- A false one is a contract failure, `semaprax.contract.v1/1`, as of a false
  `requires`. `run` and a native program name the clause and the step:
  `contract: invariant s >= 0 after a pass in demo.sum`, or `at entry`.
- A clause takes what a `requires` takes and the locals of the function. It calls no
  function with an effect (`SPX-C102`), assigns nothing and does not leave the loop
  (`SPX-P106`).
- `fmt` prints the invariants first, then `decreases`, in the line of the loop.
- `for` and `while let` take no clause; the refusal shows the loop that does.
  `invariant` stays an ordinary name elsewhere.
- In the graph each clause has two functions with the identities
  `loop:<function>#<number>.entry` and `.pass`, whose `requires` is the clause.
  `doc`, `properties` and a verdict list only the functions of the author.
- `check --contract-verdict` proves the `ensures` of `demo.sum` from its invariants:
  they hold at entry, one pass keeps them, and with `i >= n` they give the result,
  without an overflow on the way. It names the step that it cannot show, and says
  that the loop ends only when the `decreases` is shown too. See
  [the contract verdict](CONTRACTS-AND-TESTS-FACTS-V1.md#loop-invariants-body_invariants).

## Admitted profile (v1 only)

Loop conditions and bodies may contain only Copy-scalar operations:

- scalar literals and names (`i64`, `i32`, `u8`, `char`, `f32`, `f64`, `bool`);
- checked scalar arithmetic, comparisons, and lazy boolean operators;
- nested `if`s over scalars;
- blocks with scalar statements, scalar `let` bindings (including `let mut`),
  and existing simple local assignment;
- monomorphic calls to functions whose parameters are all by-value scalars
  and whose result is a scalar;
- nested `while` statements obeying the same rules.

Everything else is rejected at compile time with `SPX-T252` rather than
approximated: record construction/update/projection, variant construction,
match expressions, postfix `?` propagation, string literals, method calls,
generic calls, calls with non-scalar signatures or ownership modes, unsafe
boundary statements, and any ownership change to an outer binding inside the
loop. Records whose fields are all Copy scalar are also rejected in v1 even
though their construction adds no cleanup edges today; rejecting is the
conservative choice until aggregate lowering inside loops is separately
evidenced.

[Owned String Loops v1](OWNED-STRING-LOOPS-V1.md) additively admits string
literals and compiler-owned `string_*` calls in loop bodies and the
same-owner append `text = string_concat(text, more)`; a string value in a loop
condition stays `SPX-T252`. The rest of this section describes the v1 scalar
profile.
[Owned String Loops v2](OWNED-STRING-LOOPS-V2.md) additionally admits user
String calls and matches over Copy scalars or variants with only Copy scalar
payloads, with ordinary exhaustiveness and guard checks.
[Loop Copy Variant Construction v1](LOOP-COPY-VARIANT-CONSTRUCTION-V1.md)
additionally admits concrete Copy-scalar constructors within those loops.
[Copy Record Collections v1](COPY-RECORD-COLLECTIONS-V1.md) additionally admits
construction and projection of a flat Copy record, and private calls that take
or return one by value.

### Copy records and generic calls

The refusals of generic calls, record updates and most record construction
guarded the zero-cleanup rule below: an owned operand or field needs an edge
that releases it on every iteration. Values made only of Copy scalars need none.
A loop body or condition therefore also admits:

- a call of a declared generic function whose type arguments, instantiated
  by-value parameters and result are Copy scalars, and whose other parameters
  borrow a vector of them, with at most the effects other loop calls may use:
  `best = larger<i64>(i, best, i > best);`. The call may omit the type arguments
  where a call outside a loop may. In a generic function it may pass on a type
  parameter, `larger<T>(item, best, true)`; each instance has to follow this rule;
- construction, field reads, by-value passing and return of a flat Copy record,
  meaning a record with at least one field whose every field is a Copy scalar
  after type substitution, also when it is generic, has more than eight fields
  or has no `@id`; and
- `value with { field: next }` over such a record.

Operands are scanned like any other loop expression, evaluation stays left to
right, and an update completes before the binding is replaced. These keep
`SPX-T252`: generic calls with an owned, `own` or other borrowed parameter or an owned
result, updates of records with owned or nested fields, and classes. `Vec<R>` elements keep
the narrower record shape of their own profile.

### Class methods

`value.method(args)` is a call whose first argument is the receiver. A loop
body or condition admits it, and `super.method(args)`, when

- the class of the receiver has only Copy scalar fields, inherited ones
  included, so that no pass moves or releases the receiver, not even through the
  upcast to the parent; and
- the method has the parameters, result and effects that a function called in a
  loop may have.

HIR validation decides this for the class of the receiver, so another class with
the same method name does not matter. The scans before type checking refuse a
name only when no class with it qualifies. Both refuse with `SPX-T252`, also in
reports and editors that verify a file without running it; a name that no class
has gets its ordinary `SPX-T203`. Construction, field reads and
results of a class type stay refused in loops: bind the value before the loop,
and read a field through a method.

The interpreter, C11 and Core Wasm agree on own and inherited methods and on
`super`, also when they print or take and return text; on Core Wasm the
[`text-toolkit-v1` package](WASM-TEXT-TOOLKIT-V1.md) runs those. The owning gates are
`language::loop_method_calls`, `language::receiver_class_routes` and
`language::printing_web`.

[IO Lines v1](IO-LINES-V1.md#cursor-transitions) owns the additive same-owner
renewal of an explicitly identified one-`Bytes`-plus-`usize` record. Its
OPT-702 source extension permits independent whole named `Slice<u8>`/`str`
borrow operands on an effect-free nongeneric renewal call. Ordinary loans,
left-to-right staging, and the existing renewal cleanup protocol still apply;
the extension's executable gate remains pending. This is a loop-only renewal
profile: an ordinary one-pass owned pipeline uses a fresh binding for the
returned owner instead of assigning it back to the consumed binding.

This restriction means admitted loops contribute **zero** new cleanup slots,
transitions, or finalizers: the CleanupPlan v2/v3 schema set, the plan
builder, the independent replay gate, and every serialized plan for programs
without while syntax are byte-identical to pre-feature output.

The additive [Named String Length Conditions v1](STRING-LENGTH-CONDITIONS-V1.md)
admits `string_len(namedString)` in conditions as an allocation-free borrowed
inspection. Other allocating String condition expressions remain refused.

## Indexed Byte Loop v2

The additive v2 profile admits immutable indexed byte inspection without
opening general aggregate execution inside loops. A loop condition or body may
call only the compiler-owned `byte_len` and `byte_get` byte operations in
addition to the v1 forms. The slice argument must already be an authenticated
non-escaping `Slice<u8>` place; constructing a view, copying `Bytes`, or
performing any allocation in the loop remains rejected.

The sole admitted aggregate expression is an exhaustive, guard-free match over
the direct result of compiler-owned `byte_get` with the exact authenticated
compiler-prelude `Option<u8>` instance. It has exactly the `Option::Some {
value: <u8 binding> }` and `Option::None {}` cases, and both arm results must
remain Copy scalars admitted by the surrounding loop profile. Out-of-range
indices are ordinary total reads selecting `None`; they are not diagnostics or
target traps. General variant matches, aliases of authored `Option<u8>`,
guards, nested aggregate patterns/results, `?`, owned data, imports, effects,
and calls that can allocate or alter cleanup liveness remain closed.

The indexed match itself adds no storage leaf, cleanup action, failure source,
or plan back-edge. Source resolution and hostile-HIR validation independently
authenticate the byte-operation identity, exact carrier/member identities,
field binding type, arm inventory, result type, and recursively admitted arm
expressions before existing interpreter, native, or Wasm match lowering runs.

The later [Owned String Loops v2](OWNED-STRING-LOOPS-V2.md) widens match
admission beyond the original exact `byte_get` form. The original byte
identity, type, ownership, and non-exhaustive hostile controls remain
independently checked by general HIR validation.

## Cleanup-plan contract for loops

The cleanup CFG remains acyclic (the independent replay gate authenticates
acyclicity). An admitted while statement therefore lowers to one linearized
iteration: the condition's Boolean result branches into one body pass or the
loop continuation, and the builder fails closed if that pass could change
owned liveness. Under the Copy-scalar admission profile this representation
is observationally exact for every cleanup event — loop entry liveness equals
body liveness equals loop exit liveness, so every failure exit finalizes
exactly what was live on loop entry regardless of iteration count. General
loops with owned storage require the RFC 0003 phase 7 extension before any
plan may contain a back-edge.

## Graph projection

Graph serialization gains one additive `"kind":"while"` node per loop
(`"condition"` plus `"body"`), and program-level schema selection gains
**Graph v15**, selected above the whole v10–v14 lattice exactly when an
authenticated while node exists in some function body; wildcard-free
programs without while syntax keep their exact previous schema and bytes
(pinned digest evidence). Module, Agent Context, and bounded-context
projections inherit the schema string unchanged.

Patch/evidence flows stay fail-closed: their verifiers authenticate only
`semaprax.graph.v10`–`v14`, so generation refuses v15 sources up front
(`SPX-G410`) rather than emitting capsules that replay would reject.

## Diagnostics (family SPX-T2xx)

| Code | Meaning |
| --- | --- |
| `SPX-T251` | `while` condition is not exactly `bool`. |
| `SPX-T252` | A construct appears inside a while condition/body outside the v1 admission profile, or ownership of an outer binding changes inside a loop. |
| `SPX-T253` | A `while` statement appears inside a contract expression (`requires`/`ensures`). |
| `SPX-G410` | Generation of patch/workspace-evidence artifacts from a Graph-v15 (while-loop) source; those flows admit only v10–v14. |

Unknown names inside loops reuse the established diagnostics
(`SPX-T202`/`SPX-H002`); immutable-target and type-mismatch assignment errors
remain `SPX-U101`–`SPX-U106`.

## Layer behavior

- **Parser/AST**: statement recognition of `while`; `Statement::While`
  carries condition and body plus child traversal helpers so every walker
  sees both evaluated expressions.
- **Canonical formatter**: header-inline rendering with the shared block
  machinery; budgets account for both children; non-while bytes unchanged.
- **Resolver/HIR**: `ResolvedStatement::While { condition, body }` with
  canonical `.s<N>.condition` / `.s<N>.body` identity paths; the iterative
  resolver and its recursive oracle twin perform identical admission scans
  and typing checks. Generic templates reject loops outright.
- **Verifier**: the iterative verifier and its recursive oracle emit
  T251/T252/T253 in the same order; ownership drift across a loop body is
  rejected fail-closed.
- **HIR validation**: hostile-HIR re-checks the admission profile
  structurally (`SPX-H006` on violation), requires an exact `bool`
  condition, and requires body-exit liveness to equal loop-entry liveness.
- **Cleanup inventory/plans**: loops add no droppable bindings; the builder
  linearizes one admitted iteration with a state-equality guard; the
  independent replay census counts the branch/skip multiplicity explicitly.
- **Native C11**: `for (;;) { <cond>; if (!(cond)) break; <body> }` keeps
  per-iteration condition re-evaluation; checked operations jump to the
  shared epilogue on failure exactly as straight-line code does. O0/O2
  outputs are observably identical.
  For [small scalar countdown folds](BEND2-REVIEW.md#automatic-lowering-of-scalar-countdown-folds)
  the unmetered legacy emitter can put two iterations in sibling C scopes.
  Each step tests the condition before the decrement and checks the call
  status before assigning the accumulator. An odd last iteration exits at
  the second condition. Metered loops keep the single-step form.
  A separate [affine specialization](BEND2-REVIEW.md#specializing-the-same-two-folds)
  applies only to unmetered, monomorphic legacy output for a pure
  [bounded fold](SCOPED-PAIR-V1.md#bounded-countdown-folds). Scalar
  preconditions and postconditions accepted by the worker profile remain
  in place. The shortcut follows successful preconditions. Postconditions
  check the computed result before publication, including when a formula
  replaces the loop. The emitter derives its own guards independently of
  any source guarantee or proof receipt.
  After the decrement the update must be `acc = (acc * k + term) % m`,
  with nonnegative literal `k` and positive signed `i64` literal `m`.
  The term can be the counter or a nonnegative `i64` literal, including
  zero. Its upper bound is `max(initial_count - 1, 0)` for the counter
  and the literal itself for a [fixed increment](BEND2-REVIEW.md#fixed-increments-on-both-compilers).
  The emitter checks that `(m - 1) * k + upper_bound` fits in signed
  64 bits before reducing any term. Each remainder stays below `m`,
  so this bound applies on every step. Repeated squaring at emission
  time computes a scale and offset below `m`. Two products of residues
  and a residue fit in the emitter's unsigned 128-bit intermediate.

  At runtime the [wide product](BEND2-REVIEW.md#wide-countdown-products)
  uses portable C11. If `scale * (m - 1) + offset` fits in `uint64_t`,
  the generated code directly reduces `scale * seed + offset`.
  Otherwise it starts with `sum = offset`, `term = seed` and `bits = scale`.
  If the low bit is set, add the term to the sum. Double the term,
  then shift the bits right. Reduce every addition modulo `m`.
  Both operands are below `m`, so their sum is below 2⁶⁴.
  Each step preserves `sum + bits * term` modulo `m`, and the bits
  reach zero within 63 steps. The reduced sum fits in `i64`.

  With no trace, the original count and a seed in `[0, m)`, the
  calculation sets the final accumulator and zeroes the count.
  Otherwise the original checked loop runs with its original inputs.
- **Wasm**: `block $exit { loop $top { <cond> i32.eqz br_if 1 <body> drop
  br 0 } }`; failures use the same host imports/traps as straight-line code.
- **Interpreter**: per-node fuel charging bounds every iteration; exhaustion
  reports the existing fail-closed exhausted outcome. No admission widening
  was required beyond accepting the statement itself.

## Evidence

`tests/language/while_loops.rs` pins canonical round-trips, deterministic Graph-v15
serialization plus the untouched non-while byte pin, CleanupPlan structural
equality against unrolled equivalents, stable regressions for every new
diagnostic, native C11 O0/O2 success and condition-dependent
division-by-zero status parity, Node/Wasm equivalence including the same
normalized failure, interpreter agreement, and a fuel-exhaustion fail-closed
case. `examples/while_loops.spx` exercises digit-summing and factorial loops
under the example check/fmt gates.

## Non-claims

This tranche does not claim `break`/`continue`, static termination proofs,
loops over aggregates/resources or any non-Copy content inside loops, field
mutation, cleanup-plan back-edges, generic-template loops, patch/evidence
admission for while-bearing programs, property-test generation inside loops,
or any hosted-CI promotion beyond the gates listed above.

## Quantifiers

`forall i in a..b: p` and `exists i in a..b: p` state a condition for every
index of a range, or for one of them. They stand in `requires`, `ensures`,
`invariant`, `assert(…)` and anywhere a `bool` is read:

```text
fn pick(items: Vec<i64>, k: i64) -> i64
    requires items.len() > 0 && (exists x in items: x == k) && forall x in items: x >= 0
{ items[0] }

while i < n invariant forall j in 0..i: j <= total + 1 { … }
```

- The range is `a..b` or `a..=b`. `forall x in items: p` runs over a list by
  its name. `fmt` keeps the element spelling when it reproduces the same
  checks. The index of `x` in a diagnostic is normally `x_index`. If that
  name occurs in the list or condition, including a nested clause, the
  compiler chooses the first unused `x_index_1`, `x_index_2`, and so on.
  Only `x` is bound by the element spelling. A reference to `x_index` keeps
  its ordinary meaning. To bind an index explicitly use a range. `=>` may
  stand for the `:`, and `forall i: usize in …` says the type of the index.
  Without it the bounds determine the index type. A length or a `usize`
  bound selects `usize`, otherwise the index is `i64` even when used to read
  a list. A declared integer named `len` or `vec_len` keeps its own type.
  The length operations `items.len()` and `vec_len<i64>(items)` return
  `usize`. For a bound that reads one element from a named `Vec<i64>` or
  `Vec<usize>`, the element supplies the bound type. For example, in
  `exists j in 0..v[k]: j == 0` with `v: Vec<i64>` and `k: usize`, the
  index `j` is an `i64`. A cast on the read itself can change that type.
  A nested quantifier may read an outer index. Its own name binds
  only in its condition. In `forall n in 1..3: (exists n in 0..n: n == 0)
  && n > 0`, both the upper bound of the inner range and the last comparison
  read the outer `n`. The same rule applies to list elements.
- The condition runs to the end of its clause. In front of `&&`, `||` or
  another operator the quantifier stands in parentheses.
- An empty range is true for `forall` and false for `exists`. `&&` and `||`
  keep their order: behind a false `n > 0 &&` the quantifier does not run.
- It is checked at run time on every engine and by `properties`, as a loop
  with the step limit of a loop: the parser adds two functions for each,
  `forall_1` with the loop and `forall_1_at` for one index, which `fmt`
  leaves out again and `properties` does not list. The parser skips numbers
  that would reuse an authored name or capture a reference to either helper.
  A function named `forall_1` in the source keeps its own identity.
  Captured inputs keep their names and argument order. If an input already
  uses `quantified_low`, `quantified_high`, `quantified_at` or `quantified_held`,
  the generated loop uses the first free numbered alternative for that
  parameter or local, starting with `_1`.
  In a postcondition, `result` keeps its own binding even if an argument
  or index is named `quantified_result`. For example,
  `ensures forall i in 0..1: result == quantified_result` compares the
  returned value with that argument. The private result parameter skips
  occupied names, including the names bound by nested quantifiers.
- A `forall` that is a whole clause or one side of its `&&` names the clause,
  the function and the index where it is false: `contract: requires forall i
  in 0..n: i * k < 10 in app.small`, `arguments: i = 5, k = 2`. The first
  argument is the index, the others are what the condition reads. The status
  is that of an `ensures` in a postcondition and a `requires` elsewhere. Behind
  `||` or `!`, in parentheses, and for `exists`, the clause that holds it is
  false and no index is named. A comparison also reads the boolean value.
  For example, `false == forall i in 0..1: i > 0` is true.
- The condition reads parameters, `result`, and locals whose `let` says the
  type or begins with a literal. Any other local is refused (`SPX-P106`, with
  the `let` to write). `result` is a number or a list of numbers: `ensures
  forall i in 1..result.len(): result[i - 1] <= result[i]` and `ensures forall
  x in result: x >= 0`. Any other result is refused with the same code; state
  that where the value has a name.
- `properties` takes a false `forall` in the `requires` of the sampled
  function as an input that is none of the function. In its `ensures` the
  case has the reason `quantified_ensures_violated`, in an invariant
  `loop_invariant_violated`.
- The two functions have identities of their own,
  `quantifier:requires:app.small#forall_1_at`, so `check` asks for no `@id`,
  and `doc` and `query` leave them out. An authored `@id` matching this
  generated identity form is refused with `SPX-P103`. Only the generated
  loop for the enclosing function’s postcondition can borrow its provisional
  list result as a quantifier argument.
- When writing a postcondition back, only the helper's bare result
  parameter becomes `result`. Longer names such as `my_quantified_result`,
  quoted examples of list reads and field names retain their spelling.
- The condition has no effect: its function declares none, so a call that
  prints or reads is refused there.
- For `paths: borrow Vec<string>`, `requires forall p in paths: allowed(p)`
  lends each text to a pure `allowed(p: borrow str) -> bool` at run time.
  The formatter keeps the element spelling for reads of the corresponding
  `vec_str_at(paths, p_index)` slot. Other uses of the index need a range.
  [Property tests](PROPERTY-TESTS-V1.md#text-and-lists) sample bounded
  borrowed text lists. Use a declared test for a specific policy input.
- `check --contract-verdict` never reports a quantified clause as proved.
  A successful observation gives runtime evidence. A clause with no
  evaluation remains `not_checked`.
