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

`option.unwrap_or(fallback)` is `match option { Some(n) => n, None => fallback, }`:
`string_to_i64(word).unwrap_or(0)`. The source must show an `Option` of a scalar:
`string_to_i64`, `string_to_f64`, a function of the file that declares that result,
or a name declared with that type. The fallback is a literal or a name, because a
call would run also where there is a value. Everything else keeps `SPX-T203`.

## Names keep their owners

If a file declares `Some`, `None`, `Ok` or `Err` as a function, type, local,
parameter, field or import alias, that name has no shorthand meaning anywhere
in the file. A lone `None` arm stays a whole-value binding, as before. No
previously accepted program changes meaning.

Canonical text always prints the explicit form, so the graph, the verifiers and
every backend see constructors they already admit. The shorthand adds no element
types; [Owned Prelude Strings v1](OWNED-PRELUDE-STRINGS-V1.md) lists the
`string` payloads. The owning gate is `language::prelude_shorthand`.
