# Declaration Sugar v1

Status: implemented token-level normalization with focused local source, graph, interpreter and native C11 evidence.

Audience: language users, agent authors, and compiler contributors.

Constants, functions without a result and what a file leaves out rewrite to ordinary functions before
parsing. Canonical text prints the function.

| Written | Normalized to |
| --- | --- |
| `const LIMIT: i64 = 60 * 60;` | `fn LIMIT() -> i64 { 60 * 60 }` |
| a use of `LIMIT` | `LIMIT()` |
| `fn log(n: i64) { f(n); }` or `-> ()` | `fn log(n: i64) -> i64 { f(n); 0 }` |
| `return;` in such a function | `return 0;` |
| `fn main() -> i64 { … }` in module `app.tool` | the same with `@id("app.tool.main")` |
| `int` as a type | `i64` |
| no header in `tool.spx` | `module tool;` |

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
  Compare in a guard: `match n { value if value == LIMIT => 1, _ => 0 }`.
- In a file that imports the constant, `LIMIT` in a pattern is an ordinary new
  name that matches every value. `check --lint` reports it as
  [`SPX-LINT022`](LINT-V1.md#a-name-that-looks-like-a-constant).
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

## `main` without `@id`

- The entry function must be named `main`, so its identity needs no protection
  against a rename. Without `@id` it is accepted without the warning `SPX-S103`.
- `fmt`, the language server and `format_source` print the identity
  `<module>.main`. If the file already writes `@id("<module>.main")` for
  something else, they leave `main` as it is.
- Until then `main` has the automatic identity `auto:<module>.main`, as before
  this rule. Reports leave it out of their exports as `automatic_identity`, and
  graph revisions, patches, evidence and other stored files keep their bytes.
- Printing the identity changes the graph revision, like any change of an
  identity. Files stored for the unprinted text are then stale.
- A Project still needs the written `@id`; `fmt` adds it there too.
- Every other function without `@id` keeps the warning.

## `int`

- `int` means `i64` wherever a type is written: parameters, results, fields,
  locals, `as int`, type arguments, tuples and function types. `fmt` prints
  `i64`.
- A local, parameter, field, case binding or function named `int` keeps its
  name, also beside the type.
- A file that declares or imports a type `int`, or has a type parameter with
  that name, keeps that type. `int` is then never `i64` in the file.
- Agent and session declarations do not use the short name.

## A file without a header

- A single file may leave out `module name;`. Its module is the file name
  without `.spx`: every character except ASCII letters, digits and `_` becomes
  `_`, and a digit at the start gets `_` before it. `my-tool.v2.spx` is
  `my_tool_v2` and `2048.spx` is `_2048`. Folders do not count.
- Automatic identities and `<module>.main` contain the module name, so renaming
  the file changes them. `fmt` writes the header and ends that dependency.
- The file must begin with a declaration, `use` or `permit`. Other text, and
  source without a name that ends in `.spx`, is refused with `SPX-P104`.
- A Project requires the header: its manifest names each module. Without it
  `check` reports `SPX-G170`, `fmt` reports `SPX-P104`, and the language server
  does not format the source.
- Tools that receive only text use the name they give it: `editor` for
  `editor-buffer` and `source` for the MCP language tools.

The owning gates are `language::declaration_sugar` and `language::file_defaults`.
The owning gate is `language::declaration_sugar`.

## A computed value where a parameter borrows

`first([1, 2])` and `size(string_as_str(make()))` name the computed owner in a
block around the call, so it lives until the call has returned:

```text
{ let _o: Vec<i64> = vec_of<i64>(1, 2); first(_o) }
```

This applies to a `borrow` parameter of a function of the file (a vector, map,
record or `Bytes`), to `vec_len`, `vec_get`, `map_len`, `map_get_or` and
`map_has`, to a computed `string` passed as `borrow str`, and to `string_as_str`
of a computed `string`. A named `string` needs no block: `width(s)` is
`width(string_as_str(s))`. `make().len()` and `.is_empty()` of a computed vector
name it the same way. Arguments are evaluated left to right: every earlier one that
could be observed is named too. `if`, `match` and block arguments, arguments
that assign, and imported functions keep their refusal.

## Assigning to a parameter

A function that assigns a by-value scalar or `string` parameter, or an `own`
parameter of a `Vec`, `Map` or `Set` type, gets a mutable copy at the
start of its body, and its body reads and writes the copy. The copy takes an
owned value, as `let mut` does. `v.push(x);`, `v.sort();`, `v[i] = x;` and
`m[k] = x;` assign their name. Contracts keep reading
the parameter, which holds the argument:

```text
fn up(n: i64) -> i64 { n += 1; n }
fn up(n: i64) -> i64 { let mut _n = n; _n = _n + 1; _n }
fn add(v: own Vec<i64>, x: i64) -> Vec<i64> { v.push(x); v }
fn add(v: own Vec<i64>, x: i64) -> Vec<i64> { let mut _v = v; _v.push(x); _v }
```

A `borrow` parameter and a record are not copied: they keep `SPX-U101`.

The owning gate is `language::inferred_spellings`.
