---
name: semaprax
description: Write, check, run and fix SEMAPRAX programs. Use for .spx files, semaprax.toml projects and SPX- diagnostics.
---

# SEMAPRAX

Run `semaprax fmt <file> && semaprax run <file>`, fix the first diagnostic and follow its `help:` line. For a code without one: `semaprax help diagnostic <code>`.

## Contracts

Never weaken or delete a contract, test or expected value to make a check pass; if the contract is wrong, say so and change it explicitly. After `check` passes, break the body once so it violates the contract, confirm a test or contract catches it, then restore it. See `semaprax doc <path> --contracts`.

## First hour

- Spell the type of a `let` that holds text, a float or a list: `let text: string = …;`, `let words: Vec<string> = ["a"];`. Loops, methods and `println` need it.
- `semaprax run file.spx -- in.txt` passes arguments: `arg_utf8(0usize)`, `file_read_text(path)`; stdin: `string_from_utf8(bytes_as_slice(input))` after `let input = stdin_read();`.
- Text: `text.split(",")`, `string_lines(text)`, `parts.join("+")`, `text.replace("a", "x")`, `string_to_upper(text)`, `c.is_digit()` in `for c in text`, `string_format("{:.2}|{:>6}|{:05}", 19.987, 42, 7)`; `string_to_f64("2.5")` is an `Option<f64>`.
- `Vec<Vec<i64>>`: `vec_cell<Vec<i64>>(grid, r, c)`, `vec_row_len<Vec<i64>>(grid, r)`; a row is no value.
- Generic bodies only pass `T` on: no operator on `T`, no `Vec<T>` parameter; write `max_i64` instead.
- `Map` values are scalars or `string`, never records: `map_new<string, i64>(16usize)`, `m = map_add(m, key, 1);`, `m.len()`. Sort: `vec_sort_by<Row>(rows, "price:asc")`.
- `for borrow row in rows` visits records; pass fields (`row.name` is a `str`), not the row.
- A record or list parameter says `own` or `borrow`: `fn show(user: borrow User)`; copy its text with `string_from_str(string_as_str(user.name))`.
- A call that takes `string` consumes it: declare `text: borrow str` and pass `string_as_str(text)` to keep it.
- `Option` and `Result` hold scalars and `string`; such a parameter is `own Result<i64, string>`. Use `?` before the function owns a `string`.
- A test is `fn test_<name>() -> i64` with `assert(c);`, ending in `0`: `semaprax test file.spx`. `@given_env("N", "v")` answers `env_get_or("N", "none")` under `process.environment.read`, in tests only.
- Also: `decreases n` after `requires`; `eprintln(text)` under `process.stderr.write`; `match own r { Ok(v) => …, Err(e) => e, }` for an owned `Result`; `let n = match o { Some(n) => n, None => { return -1; }, };` exits early.

Native: `semaprax build <file> --target native -o <path>`. Project: `semaprax help new`. Unknown name: `semaprax help language find:<word>:0`. More: `semaprax help language topics`, `semaprax help library <name>`.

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
- Bindings and parameters are immutable unless `let mut`. Assignment is a
  statement (`x += 1;`, `point.x = 5;`). Replacing a `let mut` string releases
  the old owner after the RHS succeeds; active views prevent it.
- `requires`/`ensures` lines sit between signature and body; `result` names
  the return value. They are checked at run time. `ensures` cannot read an
  `own` parameter that the body returns (`SPX-O101`).
- `@id("add.commutes") law commutes(a: i64, b: i64) requires a > 0 { add(a, b) == add(b, a) }`
  states a fact over calls; `semaprax test` and `properties` sample it.
- Effects: the module lists `permit { … }`, and every function that performs
  or calls into an effect declares `uses { … }`. Missing `permit` is
  `SPX-E101`; a missing `uses` is `SPX-E102`.
- A statement `match` may have arms without a value:
  `match o { Some(n) => { total += n; }, None => bad += 1, }`; `()` and `{}`
  do nothing.
- `match` on scalars needs a final catch-all arm (`_` or a binding) without a
  guard, else `SPX-T257`.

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
