# Acyclic guard returns v1

Audience: coding agents, compiler contributors and reviewers.

Status: implementation authored; focused execution pending. The general
control-flow completion row and OPT #734 remain Partial.

A function body may end with `return value;`. It may also contain a returning
guard followed by the non-returning continuation:

```text
fn classify(value: i64) -> i64 {
    if value < 0 { return 1; }
    let doubled = value * 2;
    if doubled == 0 { return 2; }
    return doubled;
}
```

Each first guard arm must explicitly return on every path. Statements before
that arm's return are ordinary statements. Nested returning guards and
`else if` chains are admitted. An explicit final `else` must also explicitly
return on every path. A missing `else` moves the enclosing suffix into the
non-returning alternative exactly once. Ordinary non-returning statement
`if`s continue to use their existing grammar.

A terminal `match` may also use block arms that explicitly return on every
path. A suffix
after the terminal match is unreachable (`SPX-P209`). Match mode, scrutinee,
patterns, guards and exhaustiveness use the existing grammar and independent
source/HIR checks. Returning arms become ordinary value blocks, including
nested returning guards. This adds no general jump or loop-exit authority.

### Mixed arms in the final value

The final `if … else` or `match` of a function may return from some arms and
give its value in others:

```text
match value { 1 => { return 10; }, _ => 2, }
if value == 1 { return 10; } else { 2 }
```

Such a body is not normalized. It uses the
[lexical exits](LEXICAL-STRUCTURED-EXITS-V1.md), so canonical source keeps the
`return`, and that profile's type, ownership and target checks apply. A generic
function does not take it (`SPX-T226`): give both arms a value there. The
regressions are in `tests/language/returned_operands.rs`, and for a Project in
`tests/project/match_arm_returns.rs`.

### Mixed arms before further code

A statement `if` may also return from some arms while the others go on:

```text
if level > 5 { return 1; } else if level > 3 { total += 1; } else { return 3; }
total * 10
```

It takes the same lexical exits, with the same checks. An arm that goes on yields
nothing. An arm with a value before further code, as in
`if ready { return 1; } else { 2 } 3`, stays `SPX-P210`, because the value would be
dropped.

### A `let` whose other arms leave

The value of a `let` may be a `match` or an `if` with a final `else` in which
exactly one arm gives the value and every other arm is a block that ends in
`return`, `break` or `continue`:

```text
let value = match find(c) { Some(value) => value, None => { return 5; }, };
let half = if value % 2 == 0 { value / 2 } else { return value; };
half + 1
```

The rest of the block moves, once, into the arm that gives the value, and
canonical source shows that form:

```text
match find(c) { Some(value) => { if value % 2 == 0 { let half = value / 2; half + 1 } else { return value; } }, None => { return 5; }, }
```

A pattern name that the moved code also uses gets a new name, such as `n_1`. The
checks are those of the form shown, so the function must be able to end in such a
`match`: a result of `Bytes`, a vector or a variant that owns stays `SPX-T258`, except
for the two-arm `match` on scalars of [Pattern Sugar](PATTERN-SUGAR-V1.md), and
a generic function stays `SPX-T226`. An assignment takes the same value,
`limit = match find(c) { Some(n) => n, None => { return 5; }, };`, also as `+=`
and for a field, and stands in the arm that goes on:
`match find(c) { Some(n) => { limit = n; … }, None => { return 5; }, }`. Two arms
with values and a `match` inside a larger expression stay `SPX-P106`; write the statement form
above. Each such `let` nests the rest of its block, so a block takes about 60; a longer
chain keeps its form and stays `SPX-P106`. The regressions are in
`tests/language/let_exits.rs`.

A generic function does take the plain guard, `if … { return …; }` before the
rest of its body: that is projected as a value, like below.

Canonical source otherwise projects this profile as existing value
control flow:

```text
fn classify(value: i64) -> i64 {
    if value < 0 { 1 } else {
        let doubled = value * 2;
        if doubled == 0 { 2 } else { doubled }
    }
}
```

The normalized AST is the authoritative meaning, including its lexical
scopes. The continuation is moved without cloning, and else-if alternatives
receive the same empty block wrapper as the existing value grammar. Parsing
canonical source therefore reproduces the same expression identities,
semantic graph, cleanup and loan plans, cache authority and target program.
Programs without an adjacent-operand `return` retain their original parser
route. A binding or call named `return` remains an ordinary identifier;
`return + 1`, `return - 1`, and `return(value)` keep their previous meaning.
To return a negative or grouped value without that ambiguity, use
`return { -1 };` or a named value.

This is syntactic normalization, with no new HIR exit authority, cleanup CFG
edge or target jump. Source verification, HIR validation and independent
cleanup/loan replay all see ordinary blocks and value `if`s. They continue to
check result types, consuming argument order, owned liveness, lazy effects,
sticky failure, provisional results and postconditions. A returned expression
must complete successfully before its enclosing function can publish a
result. Failure evaluating the expression or checking an `ensures` clause
keeps the ordinary selected-status path.

Code after an unconditional return is rejected with `SPX-P209`, not erased.
An explicit returning guard arm with a fallthrough value is `SPX-P210` when code
follows. Test the returning case on its own first: `if a && b { return value; }`.
Normalization checks the existing 128-level source nesting limit before
recursively materializing a continuation; final AST depth uses the same
independent source-depth gate and `SPX-P207`. No source, graph, cleanup or
materialization allowance is increased.

Returns from loop bodies, closure bodies, arbitrary nested value blocks or
initializers remain refused with the existing contextual `SPX-P106` hint.
`break`, `continue`, labelled exits and general
control-flow proof schemas are not part of v1. This profile does not close
#734 or claim its owned loop-exit obligations.

`src/parser/return_flow.rs` owns normalization; its `match_tail` child reuses
the ordinary match-arm parser with an explicit returning-arm callback. The existing `language`
harness child `statement_if::guard_return` owns source/canonical/graph and
cleanup-plan equivalence, scalar and owned runtime paths, interpreter/native
and Core-Wasm behavior, terminal/nested guards, contextual refusal,
unreachable code and pre-materialization depth controls. The existing
`foreign_syntax_hints` module retains loop-return and ordinary-identifier
regressions. Run these owning selectors together after the implementation
batch; no benchmark improvement is claimed before a matched application run.
