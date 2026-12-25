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

## Names keep their owners

If a file declares `Some`, `None`, `Ok` or `Err` as a function, type, local,
parameter, field or import alias, that name has no shorthand meaning anywhere
in the file. A lone `None` arm stays a whole-value binding, as before. No
previously accepted program changes meaning.

Canonical text always prints the explicit form, so the graph, the verifiers and
every backend see constructors they already admit. The shorthand adds no element
types; [Owned Prelude Strings v1](OWNED-PRELUDE-STRINGS-V1.md) lists the
`string` payloads. The owning gate is `language::prelude_shorthand`.
