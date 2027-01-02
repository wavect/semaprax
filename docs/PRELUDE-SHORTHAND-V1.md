# Prelude Shorthand v1

Status: implemented parse-level normalization with focused local source, graph, interpreter and native C11 evidence.

Audience: language users, agent authors, and compiler contributors.

`Option` and `Result` constructors carry their type arguments:
`Option<i64>::Some { value: x }`. When the source already declares that type,
the arguments repeat it. This profile lets source omit them and use the short
names other languages share.

| Written | Normalized to |
| --- | --- |
| `Some(x)`, `None` | `Option<T>::Some { value: x }`, `Option<T>::None {}` |
| `Ok(v)`, `Err(e)` | `Result<T, E>::Ok { value: v }`, `Result<T, E>::Err { error: e }` |
| `Option::Some(x)` | `Option::Some { value: x }` |
| `Name::Case { … }`, `Name { … }` of a declared generic `Name` | the same with its type arguments |
| pattern `Some(v)`, `Ok(v)`, `Err(e)` | `Option::Some { value: v }` and so on |
| pattern `None` | `Option::None {}` when another arm names an `Option` case |

## Where the type comes from

Only a written type supplies arguments: the function result, for tail
expressions and `return` operands, `let name: T = …`, the parameter of a function
of the file that has no type parameters (`find(Some(4))`), the field of a record
or class (`User { age: 3, nick: None }`, also in `with`), and the declared
variable of an assignment (`best = Some(n);`). The rule reaches the
final values of blocks, `if` branches and `match` arms. Values, calls and later
uses never supply a type. A constructor elsewhere keeps `SPX-T221`, and a short
name elsewhere keeps `SPX-T203` or `SPX-T202`.

Short patterns take one binding. Nested and literal payload patterns stay
outside this profile.

## An `Option` with a fallback

`value.is_some()`, `is_none()`, `is_ok()` and `is_err()` are a `match` that gives
a `bool`, on a call or name whose `Option` or `Result` the source shows. A named
value that owns data is lent and stays usable.

`option.unwrap_or(fallback)` is `match option { Some(n) => n, None => fallback, }`:
`string_to_i64(word).unwrap_or(0)`. The source must show an `Option` of a scalar:
`string_to_i64`, `string_to_f64`, a function of the file that declares that result,
or a name declared with that type. The fallback is a literal or a name, because a
call would run also where there is a value. Everything else keeps `SPX-T203`.

## An `Option` with an error

`option.ok_or(error)` is the `Result` with the value or `error` (2026-12-25):

| Written | Printed |
| --- | --- |
| `let n = string_to_i64(t).ok_or("no number")?;`, also `n = …;` and `n += …;` | the arms `Some(n) => { … }` and `None => { return Err("no number"); }`, so it may stand in a loop and beside a live text |
| `let r = string_to_i64(t).ok_or("no number");`, `Ok(o.ok_or(3)? + 1)`, a final `o.ok_or("none")` | `{ let _if4: Result<i64, string> = …; _if4 }` with both cases built there |

- The option holds a scalar or a `string`, and the source shows it: a call as
  above, a name declared with that type, `v.pop()` or `m.get(key)`.
- The error is a scalar or a text. In the first row it may also be a record of
  scalars of the file, `ok_or(Bad { code: 4 })`, or a case, `ok_or(Bank::NoAccount)`.
- A literal, a name, a field or an `f"…"` of those is built for `None` only.
  Any other error, such as a call, runs after the option in both cases.
- `match o.ok_or(e) { … }` of a result that owns a text needs a name first:
  `let r = o.ok_or(e);`. In the second row a `?` beside a live text keeps
  `SPX-T218`, and in a loop `SPX-T252`; the first row has neither.
- Everything else keeps `SPX-T203`, whose help gives the arms.

## A record in an `Option` or a `Result`

`Option<R>`, `Result<R, E>` and `Result<T, R>` for a record or a class `R` of the
file with 1 to 16 fields, each a scalar or a `string`, and without type
parameters, parent or `requires`, is the variant that a person would declare:

| Written | Normalized to |
| --- | --- |
| `-> Option<Point>` | `-> OptionOfPoint`, and `variant OptionOfPoint { Some { x: i64, y: f64, }, None, }` in the file |
| `Result<Point, i64>` | `ResultOfPointOrI64` with `Ok { x: i64, y: f64, }` and `Err { error: i64, }` |
| `Some(p)`, `Some(Point { x: 1, y: 2.0 })` | `OptionOfPoint::Some { x: p.x, y: p.y }`, the fields as written |
| pattern `Some(p)`, then `p.x` | `OptionOfPoint::Some { x: _if1, y: _if2 }`, then `_if1` |
| pattern `Some(p)`, then `p` as a value | the same with `let p = Point { x: _if1, y: _if2 };` first |
| `find(n)?` where neither side holds a `string` | the `match` whose `Err` arm returns the error |

- Every such type was `SPX-T223`, so no accepted program changes. The printed
  variant is an ordinary declaration with identities below the module name.
- Cases of scalars are Copy and work in loops, as `Option<i64>` does. A value
  that holds a `string` is consumed by its `match`, as any variant that owns a
  text is: not in a loop, and an arm yields an `i64`, a `bool` or nothing.
- The `match` sees the type where its value is a call of a function of the file
  or a name that such a call or a declared type gave its value.
- A file that declares the name of the variant, a record with any other field
  and a record from another module keep `SPX-T223`.

### A variant in an `Option` or a `Result`

```text
variant Bank { NoFunds { need: i64 }, NoAccount }
fn withdraw(…) -> Result<i64, Bank>
    variant ResultOfI64OrBank { Ok { value: i64, }, Err { case: i64, no_funds_need: i64, }, }
Err(Bank::NoAccount)    ResultOfI64OrBank::Err { case: 1, no_funds_need: 0 }
```

A variant of the file whose cases hold scalars, fewer than 16 together, is stored as
the number of its case and the fields of all cases, zero where another case has
them. A pattern `Err(e)` builds `e` again. A variant with a text or a vector keeps
`SPX-T223`.

## A list or a map in an `Option` or a `Result`

`Option<T>` and `Result<T, E>` where one side is a `Vec` of scalars, of
`string` or of a record or variant of the file, or a `Map`, and the other side
is such a type, an `i64`, `f64`, `bool`, `usize` or `string`, is a record of
the file (#3068):

```text
fn evens(n: i64) -> Result<Vec<i64>, string>
    record ResultOfVecI64OrString { ok: bool, value: Vec<i64>, error: string, }
Ok(out)                  ResultOfVecI64OrString { ok: true, value: out, error: "" }
Err("negative")          ResultOfVecI64OrString { ok: false, value: vec_with_capacity<i64>(0), error: "negative" }
match r { Ok(v) => a, Err(e) => b }
                         match r.ok { true => { let v: Vec<i64> = r.value; a }, _ => { let e: string = r.error; b }, }
let v = evens(n)?;       let _if1 = evens(n);
                         if !_if1.ok { let _if3: string = _if1.error; return …Err { error: _if3 }; }
                         let v = _if1.value;
r.unwrap_or(spare)       match r.ok { true => r.value, _ => spare, }
r.is_ok()                match r.ok { true => true, _ => false, }
```

- An `Option` has the flag `some` and no `error`: `OptionOfMapStringI64 { some:
  bool, value: Map<string, i64>, }`.
- A variant of the file holds no list (`SPX-T215`), and an arm of `match own`
  yields a number only (`SPX-T216`). A record of owners is built, returned,
  taken apart field by field and released by every engine, so the graph, the
  cleanup plans and the three engines see nothing new.
- The side that is absent holds an empty value: an empty list, an empty map,
  `""`, `0`, `0.0` or `false`. No program reads it. The source has no spelling
  for a field of an `Option` or a `Result`, so `r.value`, `r.error`, `r.ok`,
  `r with { … }` and `r.ok = …;` are `SPX-P106` with the `match` to write, and
  so is the name of the record in a file that does not declare it. Every read
  that the rewrite builds is behind the flag: the arm of `true` reads `value`,
  the other arm reads `error`. Printed text is explicit, and there the record
  is an ordinary declaration that a program reads as any other.
- A name that its arm does not read binds nothing: `r.is_ok()` and
  `Ok(_) => …` take nothing out of `r`, which a later `match` still reads.
- When both arms can finish and one yields an owner, the generated test of
  the outcome flag can use an `if`. Only the selected branch constructs
  the result, as in [a JSON field lookup](JSON-VALUE-V1.md#reading).
  A remaining `match` arm may not leave with an owning record (`SPX-T258`).
  An arm that
  leaves, and `?`, is therefore an `if` before its statement, where the
  `match` or the `?` is the whole value of a `let`, of an assignment, of a
  statement or of the last expression of a block. The same holds for
  `Some(n) => n, None => { return Err(…); }` on an `Option` of a scalar and on
  `string_to_i64(text)`, in a function that returns such a record. Anywhere
  else, as in an argument, such an arm keeps `SPX-T258`. A `Result` of a
  number and a `string` (`i64`, `f64`, `bool`, `usize`) is not such a record,
  and in a function that returns one with a `string` error its text passes
  on: `number(part)?` and `match number(text) { Ok(n) => …, Err(e) => … }`
  at the end of a block are three reads of the outcome in front of the
  statement (`match borrow` for the flag and the number, `match own` for the
  text) and a plain `if`. The `?` may stand inside the statement,
  `out.push(number(part)?);` or `number(a)? + number(b)?`, where only names
  and literals are evaluated before it; behind a call or an operator of the
  same statement it is refused (`SPX-P106`: write `let n = number(text)?;`
  first), since the parts of a statement run from left to right.
  `Ok([a, b])` and `Ok([])` take the type of the list from the result.
- A statement has a name that no text spells. After an `if` that the rewrite
  builds, every statement takes the name that it has in the printed text, so
  the graph of the source is the graph of what `fmt` prints.
- `match borrow r` that reads a payload, a guard on an arm and a third arm
  keep their refusals. A `Vec` of lists, a `Set` and a type that the section
  above takes
  as a variant are not in this form. Every such type was `SPX-T223`, so no
  accepted program changes.

### A record or a variant that owns, in such a record

```text
record Config { name: string, port: i64 }
variant ParseError { Bad { text: string }, Missing, At { line: i64, what: string } }
fn config(n: i64) -> Result<Config, ParseError>
    record ResultOfConfigOrParseError { ok: bool, value_name: string, value_port: i64,
        error_case: i64, error_at_line: i64, error_text: string, }
Ok(Config { name: "c", port: n })   … { ok: true, value_name: "c", value_port: n, error_case: 0, error_at_line: 0, error_text: "" }
pattern Ok(c)                       let c: Config = Config { name: r.value_name, port: r.value_port };
pattern Err(e)                      let e: ParseError = if r.error_case == 0 { ParseError::Bad { text: r.error_text } }
                                        else { if r.error_case == 1 { ParseError::Missing }
                                        else { ParseError::At { line: r.error_at_line, what: r.error_text } } };
```

- A record of the file with 1 to 16 fields, each a scalar, a `string`, a list
  or a map as above, has its fields in the record of the outcome under
  `value_` or `error_`.
- A variant of the file whose cases hold scalars and at most one `string`
  each, at most 16 scalars together, is the number of its case, the scalars of
  every case under the name of the case, and one text for all cases. A value
  that is no case written in place is read by one `match borrow` for each
  field and one `match` that takes its text.
- This is the form for the types that the section above does not take: a
  variant with a text, a record with a list, and any of them beside a list or
  a map. `Result<Config, string>` stays the variant of that section, where a
  `?` beside a text keeps `SPX-T218` and an arm yields a number (`SPX-T216`).
- Such a record without a list or a map is not called in a loop
  (`SPX-T252`), as any record that holds a text and no vector.
- `unwrap_or` of a record or a variant, a variant with two texts in one case,
  a record or variant with type parameters, and a record inside a record keep
  their refusals.

The owning gate is `language::printing_web::owning_outcomes`.

## Names keep their owners

If a file declares `Some`, `None`, `Ok` or `Err` as a function, type, local,
parameter, field or import alias, that name has no shorthand meaning anywhere
in the file. A lone `None` arm stays a whole-value binding, as before. No
previously accepted program changes meaning.

Canonical text always prints the explicit form, so the graph, the verifiers and
every backend see constructors they already admit. The shorthand adds no element
types; [Owned Prelude Strings v1](OWNED-PRELUDE-STRINGS-V1.md) lists the
`string` payloads. The owning gate is `language::prelude_shorthand`.

## Option callback inputs

In `map(Some(5), positive)` or `map(None, positive)`, a local identified
`fn positive(x: i64) -> bool` supplies the input type `Option<i64>`.
This also works for the [static flat map and filter forms](FUNCTION-VALUES-V2.md#static-option-callbacks)
and aliases of their `std.option` imports. The parser needs the local
callback signature and the adapter declaration or its exact import ID.
Existing bindings of `Some` and `None` retain their meaning. Formatting
writes the explicit constructor. Resolution and type checking still validate
the import, payload and any explicit type arguments.
