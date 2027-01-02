# Function Values v1

Status: implemented private callable profile; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md).
Public callable ABI and the general iterator interface remain separate.

Audience: language users, compiler contributors, backend implementers, and
workspace-service authors.

This additive LANG-07 foundation supplies noncapturing function values for the
separately implemented closure and bounded collection-adapter profiles. It does
not complete the broader closure or iterator milestones.

## Source and eligibility

The structural type is `fn(T0, T1) -> R`, including `fn() -> R`.
A signature has zero through eight value parameters and one result. Each leaf
is one of `i64`, `i32`, `u8`, `usize`, `char`, `f32`, `f64`, or `bool`.
Function values are Copy and carry no captured environment or cleanup owner.
Pointer equality is not a source operation; callable equality rejects with
`SPX-T207`. Unsupported callable signatures reject with `SPX-T287`.

A bare name first looks for a lexical binding, then an eligible local function.
Eligible functions are ordinary, monomorphic and effect-free, with the scalar
signature above. Imports, generics, methods and capturing targets are excluded. Private monomorphic helpers may receive or return function values;
such higher-order helpers are not themselves eligible scalar function targets.
Function types in public descriptors, stored record fields and generic
substitutions remain outside this version.

```semaprax
module example.function_values;
@id("example.increment") fn increment(value:i64)->i64 { value + 1 }
@id("example.decrement") fn decrement(value:i64)->i64 { value - 1 }
@id("example.apply") fn apply(callback:fn(i64)->i64, value:i64)->i64 {
    callback(value)
}
@id("example.main") fn main()->i64 {
    let callback = if true { increment } else { decrement };
    apply(callback, 41)
}
```

A callable invocation evaluates the callable value first, then each argument
once from left to right. Argument and result types must exactly match the
signature. The selected target's ordinary contracts, checked arithmetic and
failure status apply. Failure stays sticky; results are published after
postconditions and cleanup.

## Checked meaning and graph

HIR retains `FunctionReference { target }` and `Invoke { callable, args }`.
The target is a declaration identity, not a display name, source offset or
backend address. Independent HIR validation recomputes eligibility and exact
signature compatibility before execution or graph projection.

The target universe consists of declarations actually retained by reference
expressions, ordered by declaration identity, with at most 256 distinct targets.
An invocation's graph candidate edges describe every signature-compatible target
in that universe. These are conservative possible edges, not an exact flow
analysis. Reference and invocation dependencies participate in checked closure
and cycle analysis; a callback name must never be mistaken for an unrelated
same-named global direct call.

A dependency cycle is refused (`SPX-H006`) when a function value can enter it or
one of its members takes, creates or invokes one, except for the self call
described next. Other direct recursion in the same program keeps its ordinary
run-time bound.

### Bounded recursion with a fixed callback

A function may call itself while it carries a callback:

```semaprax
module example.recursive_callback;
@id("example.increment") fn increment(value:i64)->i64 { value + 1 }
@id("example.sum") fn sum(callback:fn(i64)->i64, n:i64)->i64 {
    if n <= 0 { 0 } else { callback(n) + sum(callback, n - 1) }
}
@id("example.main") fn main()->i64 { sum(increment, 3) }
```

HIR validation admits the self call only when all of these hold:

- The function is monomorphic and effect-free, with at most eight parameters.
  Exactly one parameter is a plain function value. The others and the result
  are scalars.
- Every self call passes that callback parameter itself, in the same position.
  The body invokes only that parameter and creates no function value.
- One `i64` parameter, the same one for every self call, is passed as
  `n - k` with an integer literal `k` above zero. Each such call is in the
  `else` branch of `if n <= 0` or the first branch of `if n > 0`.
- The contracts of the function neither call it nor use a function value.
- No other path leads back to the function. A callback target or closure that
  can reach it is refused, and so is mutual recursion.

Anything else keeps `SPX-H006`. The check reads only these forms: a guard such
as `n == 0`, an early `return`, an alias of `n` or of the callback, and a
`usize` counter are refused even where the recursion would end.

The proof adds no stack space. Every self call takes a frame of the 256-frame
call-depth limit, also in tail position, because
[self tail calls](SELF-TAIL-CALLS-V1.md) admit only scalar parameters. The
callback takes a frame while it runs. Interpreter fuel, callback contracts and
checked arithmetic apply on each call. A public owned-data export on Wasm still
refuses a cycle in its call graph, since its stack bound needs one longest path.

Graph v36 adds callable types, reference identities, indirect operands and
candidate edges. Earlier graph versions and programs without function values
retain their previous bytes. Submitted projections must replay against retained
checked source/HIR; reminting a digest does not authorize a forged target or
signature. ProgramRoot associations use those same checked graph facts.

## Retained workspace roots

A retained workspace containing function values uses semantic-program v3 and its
v3 digest domain. Its `checked_callable_closures` contains the independently
validated graph for each callable or generic-bearing entry, public API, or tests
role. A role combining generics and callables has one Graph v36 closure containing
both sets of facts. ProgramRoot binds these graphs through the semantic-program
digest; exact-source replay also binds SourceProjection. A changed target cannot
be paired with the prior root. Workspaces without function values preserve the
semantic-program v1/v2 schemas and bytes. This adds internal body support without
admitting function-valued public workspace signatures.

## Runtime representation

The interpreter retains the checked target identity and resolves it through its
admitted function closure. Native lowering uses signature-specific C function
pointer types with the existing context, status and output-result ABI. Wasm
lowering uses a deterministic funcref table and typed `call_indirect`.
Backend addresses and table indexes are projections, never semantic identities.
Legacy Wasm modules without callable features do not gain a table. A module
with an unused callback helper may require an empty table for validation even
when it contains no reference targets.

No engine may replace indirect selection with a source-name rewrite, weaken
contract checks, reinterpret a signature, or add ambient host authority.

## Required evidence

The focused corpus must cover all eight scalar leaves, zero/eight parameter
bounds, dynamic target choice, copying/passing/returning callable values,
shadowing, nested invocation, contract and argument failures, exact deterministic
source/graph/Wasm round trips, and repeated interpreter/C11 O0/O2/Wasm execution.
Hostile coverage must reject unknown or ineligible references, altered signatures,
forged graph targets/candidates, excess target count, public callable boundaries,
and unsupported generic or owned signatures. Frozen graph and backend fixtures
remain preservation evidence. The implemented corpus has hosted-green release
evidence; changed behavior requires its own executable checks.

## Batch verification status

The original local combined v1/v2 language selector passed 15 cases, including
required C11 O0/O2 and Node execution, the signed table-index boundary, lexical
binding precedence, generic template hostility, and owned-export argument
snapshots. Two additional adapter runtime corpora passed on interpreter, native
O0/O2 and Core Wasm, checking all eight scalar types, empty input, selection/fold
order, callback failure and balanced owner settlement. Eight library hostile
cases and four workspace checks passed, including v3 ordinary/mixed callable
bodies and v4 retained unused generic callback templates. Comment-only edits
preserve semantic identity while changing the exact-source ProgramRoot.

Each nested function parameter or result type consumes one of the 128
recursive type edges, including an arrow after its parameter list has
closed. Generic type arguments share that depth. Descending beyond the
limit produces `SPX-P207` at the offending type. Independent sibling
parameters start from the same parent depth.

The flat 65-target source corpus passed without stack overflow; the supplied
deep source reproductions reject with the documented SPX-P207 nesting bound.
These counts describe the historical local witness, not the current test
inventory. The released implementation's current classification is HOSTED GREEN.

[Function Values v2](FUNCTION-VALUES-V2.md) owns private generic callbacks.
[Closures v1](CLOSURES-V1.md) and [v2](CLOSURES-V2.md) already implement scalar
snapshots and their generic/loop construction. Owning captures, general iterator
interfaces and public callable ABI remain unfinished; scalar captures are no
longer a wholly future feature.

## Static callback effects

When the same helper should accept both a pure function and one that writes
output, put `callback.` followed by the parameter name in the helper's
`uses` clause. State the actual effects at the call site.

```semaprax
module demo.callback;
permit { process.stdout.write }

@id("demo.apply")
fn apply(f: fn(i64) -> i64, x: i64) -> i64
    uses { callback.f }
{
    f(x)
}

@id("demo.next")
fn next(x: i64) -> i64 { x + 1 }

@id("demo.print")
fn show(x: i64) -> i64 uses { process.stdout.write } { println("out"); x }

@id("demo.main")
fn main() -> i64 uses { process.stdout.write } {
    let log = show;
    apply(log, apply(next, 1)) - 2
}
```

The `next` instance is pure. The `show` instance requires
`process.stdout.write`. The usual module, entry and host permission checks
still apply. A symbolic parameter grants no authority. A plain function
parameter without the marker still accepts only pure values.

Use one callback parameter, or [two](#two-callbacks), on an ordinary
monomorphic helper, with at most
eight parameters total. The helper may also take scalar values and
borrow vectors of those scalars. The callback receives only scalar values.
The callback returns a scalar. The helper can return a scalar or an owned
`Vec<i64>`. A vector result follows the usual checked ownership, cleanup
and publication rules. The result type does not expand which effects may
repeat in a loop. The [map and filter consumer](../examples/effectful-list/README.md)
uses this to collect results without invoking a callback twice. Both
functions require explicit identities. Invoke the parameter directly in the body, or
[forward it](#forwarding-a-callback). An immutable,
unannotated alias in the outer caller block may name one target before use.
An ordinary caller with an explicit identity may also bind an immutable choice
between two direct named candidates, for example
`let chosen = if flag { next } else { show }; apply(chosen, x)`.
The condition is evaluated once at the binding. Each use selects the matching
instance using that saved boolean. The callback cannot escape.
The caller needs the union of both candidates' effects and the helper's own
effects, and the ordinary
module, entry and host permission checks still apply. A function parameter
shadows a top-level function of the same name inside the helper. Other computed
targets, escaping aliases and callback calls in contracts are outside this
profile.
Invalid rows and unresolved callback arguments produce `SPX-E160`.

In a single file, a caller that omits its `uses` list inherits the effects of
the named target or both alternatives. The usual module permissions still
apply. A written `uses` list on the caller must cover the callback effects.
A missing permission at the helper call names the helper and target, such
as `apply(emit)`. Inference cannot supply a missing host grant.

Source formatting retains the helper and all aliases. The compiler checks
the body with a pure parameter even when unused. For each distinct target
it also checks a private instance with an ordinary direct call, evaluated
left to right. Erasure removes only a statically resolved name. The program
may generate at most 64 instances covering at most 1 MiB of helper source.
A choice copies the call subtree into two arms. The compiler counts the
expressions in each subtree before copying, including earlier expansions,
and sums their source span lengths. It refuses more than 16,384 copied
expressions or 1 MiB in cumulative span lengths with `SPX-E160`.

The source graph lists `effect_instances` by template, callback, instance
identity and concrete effects. For a choice, its then-candidate row also carries
an optional `choices` array recording the caller identity, binding, both callback
identities and the sorted union of their effects and the helper's own. Markdown
and JSON documentation show the instances and the explicit choice under the
template. The symbolic declaration does not define a public callback ABI.

### Forwarding a callback

A helper may have effects of its own beside the symbolic one, and may pass its
callback to another helper that declares a callback effect. Here `run_tools`
writes its own progress and gives the tool to `call_tool`:

```semaprax
module demo.dispatcher;
permit { process.stdout.write }

@id("demo.call_tool")
fn call_tool(tool: fn(i64) -> i64, value: i64) -> i64
    uses { callback.tool }
{
    tool(value)
}

@id("demo.run_tools")
fn run_tools(tool: fn(i64) -> i64, value: i64) -> i64
    uses { callback.tool, process.stdout.write }
{
    let mut total = value;
    for round in 0..2 {
        println("round");
        total = call_tool(tool, total);
    }
    println("done");
    total
}

@id("demo.next")
fn next(value: i64) -> i64 { value + 1 }

@id("demo.report")
fn report(value: i64) -> i64 uses { process.stdout.write } {
    println("tool");
    value + 10
}

@id("demo.loud")
fn loud(flag: bool) -> bool uses { process.stdout.write } {
    println("choose");
    flag
}

@id("demo.main")
fn main() -> i64 uses { process.stdout.write } {
    let quiet = run_tools(next, 1);
    let noisy = run_tools(report, 1);
    let chosen = if loud(true) { report } else { next };
    let picked = run_tools(chosen, quiet);
    if quiet == 3 && noisy == 21 && picked == 23 { 0 } else { 1 }
}
```

`choose` is printed once, before the last call. `run_tools` needs
`process.stdout.write` for its own lines even when the tool is pure.

- The wrapper must declare `callback.` with the name of its own parameter.
  Leaving it out is `SPX-E160`. The signatures of both parameters must be equal.
- The wrapper's `uses` must cover the own effects of each helper it calls. A
  missing one is `SPX-E102` and names the wrapper. In a single file the two
  output effects are added, as for any function. The effects of the callback
  itself belong to the caller that names it.
- A Rust interface can grant `callback.registry` or `callback.result` as an
  ordinary effect through a matching native import and status domain. A helper
  forwarding `callback.f` must keep the native effect in its own row if it
  uses the import. A symbolic parameter cannot also claim the granted name.
- Each helper in the chain gets an instance for each callback. Its effects are
  the union of its own, those of the callback and those of the instances it
  forwards to. Calls in an instance are ordinary direct calls, so evaluation
  order, ownership and cleanup after a failure follow the ordinary rules.
- A graph row also has `helper_effects`, `callback_effects` and, for a wrapper,
  `forwards`: the template and instance identity of each helper it forwards to.
  Documentation lists the same links.

Limits that remain:

- A callback passes through at most 16 helpers. The instances of a chain count
  toward the 64 instances and 1 MiB of the program.
- Forwarding cannot be recursive, neither to the same helper nor through
  others (`SPX-E160`).
- A wrapper forwards only its own parameters, by name. It cannot alias one, choose
  between it and another function, or give a helper a different named callback.
  Choices belong in the ordinary caller.
- A loop admits only calls whose effects may repeat. `random.read` and
  `fs.write`, for example, cannot, also through a callback.
- A package cannot export a helper with a callback effect. In a retained
  workspace, a helper with effects of its own cannot take a function value from
  another module.

### Two callbacks

A helper may take two callbacks. Each has its own name, signature and
`callback.` entry in `uses`.

```semaprax
module demo.pipeline;
permit { process.stderr.write, process.stdout.write }

@id("demo.step")
fn step(load: fn(i64) -> i64, report: fn(i64) -> i64, value: i64) -> i64
    uses { callback.load, callback.report }
{
    let got = load(value);
    report(got)
}

@id("demo.twice")
fn twice(first: fn(i64) -> i64, second: fn(i64) -> i64, value: i64) -> i64
    uses { callback.first, callback.second, process.stdout.write }
{
    println("pass");
    let once = step(first, second, value);
    step(second, first, once)
}

@id("demo.next")
fn next(value: i64) -> i64 { value + 1 }

@id("demo.show")
fn show(value: i64) -> i64 uses { process.stdout.write } {
    println("show");
    value * 2
}

@id("demo.warn")
fn warn(value: i64) -> i64 uses { process.stderr.write } {
    eprintln("warn");
    value + 10
}

@id("demo.loud")
fn loud(flag: bool) -> bool uses { process.stdout.write } {
    println("choose");
    flag
}

@id("demo.main")
fn main() -> i64 uses { process.stderr.write, process.stdout.write } {
    let quiet = step(next, next, 1);
    let mixed = step(next, show, 1);
    let both = twice(show, warn, 1);
    let source = if loud(true) { show } else { next };
    let sink = if loud(false) { warn } else { next };
    let picked = step(source, sink, 3);
    let same = step(source, source, 1);
    if quiet == 3 && mixed == 4 && both == 44 && picked == 7 && same == 4 { 0 } else { 1 }
}
```

- Each ordered pair of targets has its own instance. Its effects are the union
  of both targets, the helper's own effects and those of the instances it
  forwards to. For example, `step(next, next)` stays pure.
- A wrapper may forward its callbacks in either order, one of them alone, or
  one to both slots. Every signature must match exactly.
- Each choice is evaluated once, at its binding, in source order. Two choices
  give four exclusive copies of the call. The caller needs the effects of all
  four, even when a target is never selected. One binding in both slots always
  selects the same target.
- A missing caller effect is `SPX-E102`. It shows the call, such as
  `twice(show, warn)`, and the help names the callback that has the effect. A
  refused argument is `SPX-E160` and names the helper and its parameter.
- The graph row has `callbacks`, with the `parameter`, `callback_id` and
  `effects` of each slot, instead of `callback_id` and `callback_effects`. Each
  of its `choices` also lists the `parameters` that the binding selects.

A third callback, and a plain function parameter beside a callback with an
effect, are `SPX-E160`. Both callbacks must be invoked or forwarded. Every pair
counts toward the 64 instances, and a call with two choices counts three copies
toward the limit on copied expressions. The limits of forwarding apply too.
