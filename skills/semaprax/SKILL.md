---
name: semaprax
description: Write, check, run and fix SEMAPRAX programs. Use for .spx files, semaprax.toml projects and SPX- diagnostics.
---

# SEMAPRAX

Run `semaprax fmt <file> && semaprax run <file>`, fix the first diagnostic and follow its `help:` line. For a code without one: `semaprax help diagnostic <code>`.

## Contracts

Never weaken or delete a contract, test or expected value to make a check pass; if the contract is wrong, say so and change it explicitly. After `check` passes, break the body in one way that violates the contract, confirm a test or contract catches it, then restore it. Review: `semaprax doc <path> --contracts`.

## Source

Run `semaprax fmt <file>` before `semaprax check <file>`.
Native: `semaprax build <file> --target native -o <path>`.
The `fused-construction-v1` opt-in requires `--managed-bytes N`.
Web source profiles: `internal-strings-v1` or `text-toolkit-v1`.

Count: `for i in 0..n { total += i; }`. Declared `Option`/`Result` types admit
`Some(x)`, `None`, `Ok(v)`, `Err(e)`.

## Project

Starters: `semaprax help new`; create: `semaprax new <directory>
--template <template>`. `semaprax.toml` declares modules, tests, dependencies,
capabilities, targets, Project profile. Then run
`semaprax check <directory>` and the README test or run command. Project profiles are distinct from single-file web
profiles.

Native UTF-8 file command: `source-command-file-text` declares `source-command.v1`,
`argv-utf8+file-text.v1`, and `native64`; it refuses Web, Wasm, and npm targets.

## Discovery

Find application routes with `semaprax help language author:routes`.
Find checked tasks by Project profile and target with `semaprax help language author:tasks`.
Language operations: `semaprax help language author:find:<word>:0`.
Library declarations: `semaprax help language find:<word>:0`;
Pages continue.

Library signatures, profiles and dependencies: `semaprax help library <module|name|stable-id>`.
Checked examples: `semaprax help shapes <kind|stable-id|path#stable-id>`.
Syntax: `semaprax help language <topic>`; `topics` lists topics. Reference: `semaprax help language all`.

Statement-tail exits:
`semaprax help language author:lexical-exits`.

Help grants no capability or profile.

## A complete file

```semaprax
module app.hello;

@id("app.main")
fn main() -> i64
{
    42
}
```

- One `module dotted.name;` per file, first. A single file may omit it and is
  then named after itself.
- Give every declaration except `main` an `@id("dotted.stable.name")`. Without
  it the compiler warns `SPX-S103`; a function rename then changes its identity.
  `run` calls such a function; `interpret --function`, failure-site and trace
  reports, Projects and exports need the explicit `@id`.
- The entry point is exactly `fn main() -> i64`. There is no other signature.
- Return types have no ownership qualifier: write `-> string` or `-> Vec<T>`,
  never `-> own string` or `-> own Vec<T>` (`SPX-P106`). In function signatures,
  `own` and `borrow` qualify parameters; the result type determines ownership.
- A function body is statements (`let`, assignment, `if`, `while`, `for`,
  `unsafe`) and one final expression without `;`, which is its value. Loop
  bodies and statement `if` branches need none. Intermediate Copy scalars admit
  `expr;`; other discarded results need a binding (`SPX-T315`).
  `fn log(n: i64) { … }` declares no result; its body ends without a value or
  with `;`.
- Source blocks, delimiters, unary chains, and expression trees may nest at
  most 128 levels; `SPX-P207` asks you to extract a named helper. Each `+` of
  a flat sum nests one level and each `else if` two; use a loop or a `match`.
  A function with too many branches and owned values gets the same code.
- Let `fmt` lay out the file. The canonical form also spells out the short
  forms below.

## Control flow, contracts, effects

```semaprax
module app.flow;

permit { clock.read }

@id("flow.digit_sum")
fn digit_sum(value: i64) -> i64
    requires value >= 0
    ensures result >= 0
{
    let mut remaining = value;
    let mut total = 0;
    while remaining > 0 {
        total = total + remaining % 10;
        remaining = remaining / 10;
        remaining > 0
    }
    total
}

@id("flow.classify")
fn classify(value: i64) -> i64
{
    match value { 0 => 0, -1 | -2 => -9, n if n < 0 => -1, _ => 1, }
}

@id("flow.tick")
fn tick(value: i64) -> i64
    uses { clock.read }
{
    value + 1
}

@id("app.main")
fn main() -> i64
    uses { clock.read }
{
    let mut acc = digit_sum(98765);
    acc = acc + classify(-2);
    if acc > 0 { tick(acc) } else { 0 - acc }
}
```

- As a value, `if` needs `else`; `else if` chains work. As a statement,
  `if c { x += 1; }` needs neither `else` nor a value.
- `for i in 0..n { total += i; }` counts in `i64`; write
  `0usize..vec_len<T>(v)` for `usize`. Bounds are evaluated once; `a..=b`
  includes `b`. `+=`, `-=`, `*=`, `/=`, `%=` assign.
- `for ch in text { … }` visits each `char` of a `string` or `borrow str` name
  without consuming it. Read `string_len(text)` before the loop, not in it.
- `loop { … break; }`, `if let Some(v) = o { … } else { … }`, patterns `0..=9` (own arm, no `|`)
  and literals `0xff`, `1_000` work. `if let` mixes with `else if` and admits
  exits; for `while let` write `loop { if let Some(v) = o { … } else { break; } }`. `const LIMIT: i64 = 10;` is a module
  constant without calls. `match name
  { "a" | "b" => 1, _ => 0, }` matches text, `apply(|x| x * 3, 5)` takes its
  types from `apply`, and a method may take a bare `self`.
- A `while` condition is a `bool`, checked before every iteration. Loop bodies
  admit a bounded profile of operations, calls and aggregates: see
  `help language detail:loops`. Moving an outer owner there is `SPX-T252`.
- Bindings and parameters are immutable unless `let mut`. Assignment is a
  statement (`x += 1;`, `point.x = 5;`). Replacing a `let mut` string releases
  the old owner after the RHS succeeds; active views prevent it.
- `requires`/`ensures` lines sit between signature and body; `result` names
  the return value. They are checked at run time. `ensures` cannot read an
  `own` parameter that the body returns (`SPX-O101`).
- Effects: the module lists `permit { … }`, and every function that performs
  or calls into an effect declares `uses { … }`. Missing `permit` is
  `SPX-E101`; a missing `uses` is `SPX-E102`.
- `match` on scalars needs a final catch-all arm (`_` or a binding) without a
  guard, else `SPX-T257`.
- A by-value `match` on a scalar or Copy variant may yield a flat Copy record
  (1-8 scalar fields) or a Copy variant; for other aggregates (`SPX-T258`)
  construct with `if` or extract scalars first. Arms and `if` branches may
  yield `string`; only the selected one is built.
- Generic templates reject lexical exits (`SPX-T226`): move `break`, `continue`
  and early `return` into a monomorphic function.

## Records

```semaprax
module app.rules;

@id("rules.status")
variant Status {
    @id("rules.status.todo")
    Todo,
    @id("rules.status.doing")
    Doing,
    @id("rules.status.done")
    Done,
}

@id("rules.seats")
record Seats {
    @id("rules.seats.limit")
    limit: i64,
    @id("rules.seats.used")
    used: i64,
}
    requires limit >= 1
    requires used <= limit

@id("rules.open")
fn open(status: Status) -> bool
{
    match status { Status::Todo {} | Status::Doing {} => true, Status::Done {} => false, }
}

@id("app.main")
fn main() -> i64
{
    let mut seats = Seats { limit: 3, used: 1 };
    seats.used = 2;
    let status = Status::Doing {};
    if (open(status) && status != Status::Done {}) { seats.used } else { 0 }
}
```
