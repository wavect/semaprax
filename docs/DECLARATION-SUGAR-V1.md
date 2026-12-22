# Declaration Sugar v1

Status: implemented token-level normalization with focused local source, graph, interpreter and native C11 evidence.

Audience: language users, agent authors, and compiler contributors.

Constants and functions without a result rewrite to ordinary functions before
parsing. Canonical text prints the function.

| Written | Normalized to |
| --- | --- |
| `const LIMIT: i64 = 60 * 60;` | `fn LIMIT() -> i64 { 60 * 60 }` |
| a use of `LIMIT` | `LIMIT()` |
| `fn log(n: i64) { f(n); }` or `-> ()` | `fn log(n: i64) -> i64 { f(n); 0 }` |
| `return;` in such a function | `return 0;` |

## Constants

- A constant takes an `@id` like any declaration. Another module imports it as a
  function and calls it: `LIMIT()`.
- The value uses literals, operators and constants declared above it. It has no
  block and no initialization at startup: each use evaluates the expression.
- A call in the value is refused with `SPX-P106`, also of a compiler function or
  a method: a called function could use the constant again, which never ends, and
  each use would repeat the call. Write `fn NAME() -> T { … }` and call `NAME()`.
  An earlier constant may be written `OTHER` or `OTHER()`.
- A constant may limit a loop range: `for i in 0..LIMIT`.
- The name belongs to the constant in the whole file. A local, loop variable or
  parameter with that name, a forward reference, and a constant used as a match
  pattern are refused with `SPX-P106`. A record field may share the name.
- Module constants are the only form; a `const` inside a function is refused.

## Functions without a result

- The body must end without a value. If its last item is a value, also in only
  one branch of a final `if`, the missing result type stays an error
  (`SPX-P106`), so a forgotten `-> i64` is never hidden. The arms of a `match`
  are values. End the item with `;` to discard its value: `match n { … };`.
- `return;` leaves the function, also as the last statement. `return 5;` is
  refused with `SPX-P106`.
- The call yields `0`. Call it as a statement, `log(3);`.
- `main` may use this form and then returns `0`.
- There is no unit type, and closures still declare their result.

The owning gate is `language::declaration_sugar`.
