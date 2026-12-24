---
name: semaprax
description: Write, check, run and fix SEMAPRAX programs. Use for .spx files, semaprax.toml projects and SPX- diagnostics.
---

# SEMAPRAX

Run `semaprax run <file>`, fix the first diagnostic and follow its `help:` line. For a code without one: `semaprax help diagnostic <code>`. Run `semaprax fmt <file>` only when a diagnostic asks for it.

## A complete file

```semaprax
module app.report;

@id("app.report.label")
fn label(score: i64) -> string
{
    match score { 0 => "none", n if n < 50 => "low", _ => "high", }
}

@id("app.report.main")
fn main() -> i64
{
    let mut scores: Vec<i64> = [];
    let mut next = 20;
    while next <= 80 {
        scores.push(next);
        next += 30;
    }
    let mut total = 0;
    for score in scores {
        total += score;
        println(string_format("{} is {}", score, label(score)));
    }
    println(string_format("total {}", total));
    0
}
```

Every declaration has an `@id`. In a single file `println` and `eprintln` need no effect lines; `fmt` writes them out. Nothing else is implied: arguments, files, standard input and the clock need `permit { process.args.read }` once in the file and `uses { process.args.read }` under the signature of every function that reaches them. `run` prints the value of `main` as a last line and exits 0 only in a file whose one effect is `println`; with `eprintln` or any declared effect the value is the exit status and is not printed.

## First hour

- Spell the type of a `let` that holds text, a float or a list: `let text: string = …;`, `let words: Vec<string> = ["a"];`. Loops, methods and `println` need it.
- Lists: `let mut v: Vec<i64> = [];`, `v.push(x);` grows it, `v.len()`, `v[i]` with a `usize` index. `Vec<Vec<i64>>`: `vec_cell<Vec<i64>>(grid, r, c)`, `vec_row_len<Vec<i64>>(grid, r)`; a row is no value. Sort: `vec_sort_by<Row>(rows, "price:asc")`.
- Maps: `let mut m: Map<string, i64> = map_new<string, i64>(16usize);`, `m.insert(k, 1);`, `m = map_add(m, k, 1);`, `m.get_or(k, 0)`, `m.len()`, `for (k, n) in m { … }`. Values are scalars or `string`, never records.
- `semaprax run file.spx -- in.txt` passes arguments: `args_len()` and `arg_utf8(0usize)`, a `str`, under `process.args.read`; `file_read_text(str"in.txt")` under `fs.read`; stdin, under `process.stdin.read`: `string_from_utf8(bytes_as_slice(input))` after `let input = stdin_read();`.
- A `str` is copied where a `let`, field, parameter or `string_format` takes a `string`; elsewhere: `string_from_str(s)`.
- `for borrow row in rows` visits records; `row.name` is a `str`; pass fields, not the row.
- A record or list parameter says `own` or `borrow`: `fn show(user: borrow User)`; copy its text with `string_from_str(string_as_str(user.name))`.
- A call that takes `string` consumes it: declare `text: borrow str` and pass `string_as_str(text)` to keep it.
- Text: `text.split(",")`, `string_lines(text)`, `parts.join("+")`, `text.replace("a", "x")`, `string_to_upper(text)`, `c.is_digit()` in `for c in text`, `string_format("{:.2}|{:>6}|{:05}", 19.987, 42, 7)`; `string_to_f64("2.5")` is an `Option<f64>`.
- `Option` and `Result` hold scalars and `string`; such a parameter is `own Result<i64, string>`, read with `match own r { Ok(v) => …, Err(e) => e, }`. Use `?` before the function owns a `string`.
- A `match` arm cannot yield or return a `Result` or `Option`: write `if let Some(n) = string_to_i64(text) { return Ok(n); }` and end the function with `Err("bad number")`. For a scalar, `let n = match o { Some(n) => n, None => { return -1; }, };` exits early.
- Generic bodies only pass `T` on: no operator on `T`, no `Vec<T>` parameter; write `max_i64` instead.
- A test is `fn test_<name>() -> i64` with `assert(c);`, ending in `0`: `semaprax test file.spx`. `@given_env("N", "v")` answers `env_get_or("N", "none")` under `process.environment.read`, in tests only.
- There is no shadowing: every `let` of a function has its own name. `decreases n` after `requires` names what shrinks in a recursion.

Native: `semaprax build <file> --target native -o <path>`. Project: `semaprax help new`. Unknown name: `semaprax help language find:<word>:0`. More: `semaprax help language topics`, `semaprax help library <name>`.

## Contracts

Never weaken or delete a contract, test or expected value to make a check pass; if the contract is wrong, say so and change it explicitly. After `check` passes, break the body once so it violates the contract, confirm a test or contract catches it, then restore it. See `semaprax doc <path> --contracts`.

## Rules of a file

- Return types have no ownership qualifier: write `-> string` or `-> Vec<T>`,
  never `-> own string` or `-> own Vec<T>` (`SPX-P106`). In function signatures,
  `own` and `borrow` qualify parameters; the result type determines ownership.
- A function body is statements (`let`, assignment, `if`, `while`, `for`,
  `unsafe`) and one final expression without `;`, which is its value. Loop
  bodies and statement `if` branches need none. Intermediate Copy scalars admit
  `expr;`; other discarded results need a binding (`SPX-T315`).
  `fn log(n: i64) { … }` declares no result; its body ends without a value or
  with `;`.

## Control flow, contracts, effects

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
- A statement `match` may have arms without a value:
  `match o { Some(n) => { total += n; }, None => bad += 1, }`; `()` and `{}`
  do nothing; a block arm needs no `,`.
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
