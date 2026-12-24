# Typed Holes v1

Status: authored implementation; focused qualification pending.
Audience: SEMAPRAX authors, coding agents and compiler contributors.

A hole marks an expression that is not written yet. `check` answers it with the
type the position expects and what in scope has that type, so that the next
edit can be chosen from the program instead of from a search. A program with a
hole is incomplete: nothing resolves, runs or builds it.

## Syntax

`?name` and a bare `?` are holes where an expression starts. The name is an
identifier that touches the `?`; it only labels the report.

```text
let total: i64 = ?total;
add(x, ?)
```

The postfix `?` of an expression is unchanged, because it follows an
expression and a hole starts one. Two rules keep them apart:

- A hole takes no postfix operator. `?h.x`, `?h(1)` and `?h?` are parse errors.
- After an expression, a `?` that an identifier touches starts a hole, as in
  `if ready { step(); } ?rest`. `as` and `with` are excepted, so `value?as i64`
  and `value?with { … }` keep their meaning. A bare `?` after an expression is
  always the postfix operator; name the hole there. The same holds after
  `return`: `return ?value;` returns a hole, and a bare `?` is not read as one.

`fmt` writes a hole as it was written.

## The report

Each hole is one `SPX-T235` error at its position. The other diagnostics of the
program are reported as before, and a hole causes none: its value has no type,
like the value of an unknown name.

```text
error[SPX-T235]: hole `?total` in `main` expects `i64` at holes.spx:17:22
  help: expected type: i64
    binding x: i64 (value)
    function add(a: i64, b: i64) -> i64
    built-in i64_from_i32(value: i32) -> i64
    omitted: 0 bindings, 2 functions
```

- `binding` lines name the bindings in scope whose type is the expected type
  and that have not been moved, in name order, with the mode the verifier holds
  for them: `value`, `own`, `borrow` or `shared`.
- A binding whose `let` declares a type is listed with that type, also after
  its initializer was refused.
- `function` lines give the declared monomorphic functions of the module whose
  result is the expected type, except `main`, in name order. `built-in` lines
  follow with compiler-owned functions from a fixed list of scalar and text
  conversions and queries.
- At most 8 bindings and 8 functions are listed. `omitted` counts the rest.

When the position decides no type the message is ``hole `?name` in `f` has no
expected type at this position``, the first help line is `expected type: not
determined by this position`, and up to 16 bindings in scope are listed with
their types. No function is listed.

`check --json` adds a `hole` member to the row; the six ordinary fields keep
their bytes:

```json
{"name":"total","expected_type":"i64","bindings":[{"name":"x","type":"i64","mode":"value"}],"functions":[{"name":"add","signature":"add(a: i64, b: i64) -> i64","builtin":false}],"omitted_bindings":0,"omitted_functions":0}
```

`name` is empty for a bare `?` and `expected_type` is `null` when no type is
decided. The MCP tools `check_source`, `run_source` and `check_project` and the
language server show the same rows as `check`, with the candidates in the help
text.

## Where the type is known

The expected type is read from the position alone:

| Position | Expected type |
| --- | --- |
| `let x: T = ?` | `T` |
| `return ?`, the value of the function body, a branch or `match` arm in such a position | the declared result |
| an argument of a declared monomorphic function | the parameter type |
| the condition of `if` or `while`, a `match` guard, an operand of `!`, `&&` or `\|\|` | `bool` |
| `x = ?` | the type of `x` |
| a field of a monomorphic record or class literal | the field type |
| an operand of an arithmetic or comparison operator | the type of the other operand, if that is a literal, a binding or a call of a declared function |
| an operand of an arithmetic operator beside any other operand, or of unary `-` | what the position of the whole operation expects |

Every other position decides no type in this version: an undeclared `let`, an
argument of a compiler-owned or generic function or of a method, a field of a
generic record or of a variant case, a `match` scrutinee, a `for` source, an
index, and a contract clause or record invariant.

## Refusal

`SPX-T235` is an error of the source verifier, which every route runs first:
`check`, `run`, `test`, `build` for every target, `graph`, and the same routes
of a Project report it and stop. A hole has no node in the resolved program. As
an independent check `hir::validate` refuses a resolved program in which a
parameter or local binding is spelled as a hole, whoever built it.

The [hole fill of a Project candidate draft](PROJECT-CANDIDATE-DIAGNOSTICS-V1.md)
is a different feature: it edits a draft by a hole identity and does not read
this syntax.

Gate: `cargo test -p semaprax --test cli_check_routing_v1 -- typed_hole`.
