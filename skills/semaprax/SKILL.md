---
name: semaprax
description: Write, check, run and fix SEMAPRAX programs. Use for .spx files, semaprax.toml projects and SPX- diagnostics.
---

# SEMAPRAX

Run `semaprax run <file>`. Follow the first error's `help:` or try `semaprax help diagnostic <code>`. Use `semaprax fmt <file>` when a diagnostic asks. It rewrites bodies.

## A complete file

```semaprax
@id("app.report.label")
fn label(score: i64) -> string
{
    match score { 0 => "none", n if n < 50 => "low", _ => "high", }
}

fn main()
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
        println("{score} is {}", label(score));
    }
    println("total {total}");
}
```

Single files may omit `module`, function `@id`s and `println`/`eprintln` effects. `fmt` adds the header, `main` ID, effects and `uses`. Records in lists or containing lists need `@id`s. Projects need all IDs. Declare each argument, file, stdin or clock effect once, e.g. `permit { process.args.read }`. `fn main()` exits 0. For `return 2;` use `-> i64` and a final value. Effects make it the exit status. Pure files print it.

## First hour

- Infer types in `let words = text.split(",");`, `let names = ["a", "b"];`. Type lists like `let mut v: Vec<i64> = [];`, `let w: Vec<f64> = [1.5];`.
- `v.push(x);`, `v.len()`, `a == b`, `v[i]` (`usize` or `i64`), `n as usize`, `v.len() as i64`. For `Vec<Vec<i64>>` use `grid[r][c]` or `vec_cell<Vec<i64>>(grid, r, c)`, `vec_row_len<Vec<i64>>(grid, r)`. Sort with `vec_sort_by<Row>(rows, "price:asc")`.
- `let mut m: Map<string, i64> = map_new<string, i64>(16usize);`, `m.insert(k, 1);`, `m = map_add(m, k, 1);`, `m.get_or(k, 0)`, `m.len()`, `for (k, n) in m { … }` in key order. Store scalars, `string` or records. Or index `v[m[k]].qty`.
- `semaprax run file.spx -- in.txt` needs `process.args.read` for `args_len()`, `arg_utf8(0)` (`str`), `arg_i64(0)` (`Option<i64>`). Use `fs.read` for `file_read_text(str"in.txt")`, `process.stdin.read` for `stdin_text()`.
- `str` copies into `string` in bindings, fields, arguments and `string_format`. Else use `string_from_str(s)`.
- In `for borrow row in rows`, pass fields only.
- Use `own` or `borrow` for records and lists, e.g. `fn show(user: borrow User)`. Text fields copy into `string`.
- Calls taking `string` consume it. To keep it, use `text: borrow str` and pass `string_as_str(text)`.
- `text.split(",")`, `string_lines(text)`, `text.words()`, `text.count(",")`, `parts.join("+")`, `text.replace("a", "x")`, `string_to_upper(text)`, `c.is_digit()` in `for c in text`, `string_format("{:.2}|{:>6}|{:05}", 19.987, 42, 7)`. `string_to_f64("2.5e3")` is an `Option<f64>`. Floats offer `x.exp()`, `x.ln()`, `x.powf(2.0)`, `f64_pow(x, 3.0)`.
- `Option`/`Result` hold scalars, `string` or records of these. Read `own Result<i64, string>` with `match own r { Ok(v) => …, Err(e) => e, }`. Use `?` before owning text.
- Exit early with `let Some(n) = string_to_i64(text) else { return Err("bad number"); };`. In loops use `match f(x) { Ok(n) => …, Err(e) => …, }`.
- Pass `T` through without operators or `Vec<T>` parameters. Numbers take `max(a, b)`, `min(a, b)`, `abs(x)`.
- `semaprax test file.spx` runs `fn test_<name>() -> i64` with `assert(c);` then `0`. Mock `env_get_or("N", "none")` with `@given_env("N", "v")`. Read it live with `run f.spx --allow-env N`.
- Use distinct `let` names per function. Put `decreases n` after `requires` for recursion.
- Pop with `while let Some(v) = stack.pop() { … }`. For other cases use `loop` with `if let` and `break;`. `if let` supports exits and `else if`. Give `0..=9` its own arm without `|`. Match text with `match name { "a" | "b" => 1, _ => 0, }`.
- Literals include `0xff`, `1_000`. Module `const LIMIT: i64 = 10;` forbids calls. `apply(|x| x * 3, 5)` infers types from `apply`. Methods accept bare `self`.

Build with `semaprax build <file> --target native -o <path>`. See `semaprax help new`, `semaprax help language find:<word>:0`, `semaprax help language topics`, `semaprax help library <name>`.

## Contracts

Never weaken or delete contracts, tests or expected values to pass. Flag and correct faulty contracts explicitly. After `check`, break the body, ensure a test or contract catches it, then restore it. See `semaprax doc <path> --contracts`.

## Rules of a file

- Return types have no ownership qualifier: write `-> string` or `-> Vec<T>`,
  never `-> own string` or `-> own Vec<T>` (`SPX-P106`). In function signatures,
  `own` and `borrow` qualify parameters; the result type determines ownership.
- A parameter of a vector, map, record, variant, `Option` or `Result` that owns
  data may omit the mode: `own` where the body gives the value or a part of it
  away (returns, binds, stores, changes or passes it to an `own` parameter),
  else `borrow`; `str` is `borrow str`. `fmt` writes it. Not for `Bytes`, `T`
  or a signature without a body.
- A function body is statements (`let`, assignment, `if`, `while`, `for`,
  `unsafe`) and one final expression without `;`, which is its value. Loop
  bodies and statement `if` branches need none. Intermediate Copy scalars admit
  `expr;`; other discarded results need a binding (`SPX-T315`).
  `fn log(n: i64) { … }` declares no result; its body ends without a value or
  with `;`.
- A function can end with `return value;` or guard with
  `if condition { return value; }`. For `break`, `continue`, guard boundaries
  and pending qualification, see `help language detail:exits`.

## Control flow, contracts, effects

- As a value, `if` needs `else`; `else if` chains work. As a statement,
  `if c { x += 1; }` needs neither `else` nor a value.
- `for i in 0..n { total += i; }` counts in `i64`; write
  `0usize..vec_len<T>(v)` for `usize`. Bounds are evaluated once; `a..=b`
  includes `b`. `+=`, `-=`, `*=`, `/=`, `%=` assign. `for line in string_lines(text) { … }` reads
  a call or a list literal whose type the file declares.
- `for ch in text { … }` visits each `char` of a `string` or `borrow str` name
  without consuming it. Read `string_len(text)` before the loop, not in it.
- Bindings are immutable unless `let mut`. Assignment is a statement
  (`x += 1;`, `point.x = 5;`). Scalar and `string` parameters and an `own` `Vec`,
  `Map` or `Set` take it too: `v.push(x);`.
- `requires`/`ensures` lines sit between signature and body; `result` names
  the return value. They are checked at run time. `ensures` cannot read an
  `own` parameter that the body returns (`SPX-O101`).
- A statement `match` may have arms without a value:
  `match o { Some(n) => { total += n; }, None => bad += 1, }`; `()` and `{}`
  do nothing; a block arm needs no `,`.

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
