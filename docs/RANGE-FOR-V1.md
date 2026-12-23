# Range For v1

Status: implemented parse-level projection with focused local source, graph, interpreter, native C11 and Core Wasm evidence.

Audience: language users, agent authors, and compiler contributors.

Three spellings that agents carry over from other languages are admitted with
the meaning of statements the language already had. No semantic AST node, HIR
statement, graph schema, cleanup rule or backend primitive is added.

## Range `for`

```text
for i in first..limit { body }
```

runs `body` with `i` bound to `first`, `first + 1`, … while the value is below
`limit`. An empty or reversed range runs zero times. The parser normalizes it to

```text
let mut _if1 = first;
let _if2 = limit;
while _if1 < _if2 { let i = _if1; _if1 = _if1 + 1; body }
```

- Both bounds are evaluated once, left to right, before the first iteration.
  Changing a variable that `limit` read does not change the range.
- `i` is an immutable binding of the loop body.
- The counter advances before the body. `continue` therefore cannot skip the
  step, and the step cannot overflow because the counter is below `limit`.
- The generated names follow the `_if<n>` rule of
  [Language Ergonomics v1](LANGUAGE-ERGONOMICS-V1.md) and skip every identifier
  in the file.

The step has the type of an integer literal written as a bound, negated or not:
`0usize..n`, `-3i32..n` and `0u8..n` count in that type, and any other range
counts in `i64`. Bounds of another type keep the ordinary operand diagnostic,
with help to suffix the literal bound. A range over two
`usize` expressions therefore needs a literal bound.

The body has the admitted profile and refusals of a
[`while` body](WHILE-LOOPS-V1.md). Ranges are loop headers only, not
values.

`a..=b` means `a..b + 1`, which is also its canonical text; a literal limit is
folded. The sum is checked when the loop starts, so a limit that already is the
largest value of its type fails as an overflow. As a literal it is refused
(`SPX-P105`).

## `for` over a string vector

```text
for name in names { body }
```

reads each element of a `Vec<string>` name as a borrowed `str`, in order. The
vector stays usable after the loop. The parser normalizes it to

```text
let mut _if1 = 0usize;
let _if2 = vec_len<string>(names);
while _if1 < _if2 { let name = vec_str_at(names, _if1); _if1 = _if1 + 1usize; body }
```

`names` must be a parameter or local whose type the source spells: an
annotation, `vec_of<string>(…)`, or a function of the same file. A vector from an
imported function needs `let names: Vec<string> = split(line, comma);`. Other
sources, such as a direct call, keep `SPX-T284` with help that shows this form.
Loops over the same vector may nest. Use `string_from_str(name)` for an owned copy. The length is read once. The owning
gate is `owned_leaf_vec::loop_calls` in the `owned_data` harness.

## Compound assignment

`x += e;`, `-=`, `*=`, `/=` and `%=` mean `x = x + (e);` and so on, for a local
binding or one direct field (`point.x += 1;`). Arithmetic stays checked and
`SPX-U101` still requires `let mut`. Canonical text prints the plain assignment.
For strings, see [String Plus v1](STRING-PLUS-V1.md).

## Bodies without a final value

The value of a `while` or `for` body is discarded, so the body may end without
one. The parser supplies the `0` that source previously had to spell, and
canonical text prints it. A loop body or a statement `if` branch may also end
with an expression statement such as `f(x);`. Function bodies and value blocks
still need a final value (`SPX-P203`).

## Canonical form

`LetSyntax::RangeFor` marks the three generated bindings. The formatter prints
`for i in a..b { … }` or `for name in names { … }` only after matching the complete normal form, including
the step. A transformation that changes any generated part prints the ordinary
statements instead, so the projection never hides a changed program. Canonical
source is idempotent and comments keep their place.

The owning gate is `language::range_for`.
