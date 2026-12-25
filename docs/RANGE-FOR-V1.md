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

## Counting down and by a step

| Written | Visits |
| --- | --- |
| `for i in (a..b).rev()`, `(a..=b).rev()`, `reversed(range(a, b))` | the values of the range, the last one first |
| `for i in (a..b).step_by(k)` | `a`, `a + k`, … below `b`, for a positive literal `k` |
| `for i in range(n)`, `range(a, b)` | `0..n`, `a..b` |
| `for i in range(a, b, k)` | the same with a literal `k` other than zero; a negative one counts down while the value is above `b` |

The generated `while` counts down from the limit, or advances by `k` before the
body. A step that would leave the type ends the loop instead of failing. A step
that is no literal, or two methods on one range, is `SPX-P106` with help. A file
that declares `range` or `reversed` keeps its own function.

## Positions and other orders of a vector

| Written | Meaning |
| --- | --- |
| `for x in v.iter()` | `for x in v` |
| `for (i, x) in v.enumerate()`, `v.iter().enumerate()`, `for i, x in enumerate(v)` | each element with its position, a `usize` |
| `for x in v.rev()`, `v.iter().rev()`, `reversed(v)` | the elements, the last one first |
| `for (i, (a, b)) in pairs.enumerate()` with `pairs: Vec<(string, i64)>` | each row, its parts named, with its position |
| `for (a, b) in v.zip(w)`, `for a, b in zip(v, w)` | the elements of both at one position, up to the end of the shorter one |
| `for (i, (a, b)) in v.zip(w).enumerate()` | the same with the position |

`v` is a name whose type the source spells. Scalars are copied and texts are
lent as `str`. The length is read once. The body does not assign `v`:
`v.push(x);`, `v.sort();` and `v[i] = x;` are `SPX-T284`, as in `for x in v`.
Collect the changes in a second vector. Rows of a record vector are lent
(`for borrow row at i in rows`) and have no reverse form.

`v` and `w` of a `zip` are named vectors of scalars or texts, and the body assigns
neither. A nested pattern over any other source is `SPX-P106`.

The canonical text of these headers is the generated `while`. `fmt` prints the
header again where a parse of it gives that text byte for byte.

## A call as the source

```text
for line in string_lines(text) { … }     let _if1: Vec<string> = string_lines(text);
                                         for line in _if1 { … }
```

A loop reads its source in place, so a call, or a list literal such as `[1, 2]`,
gets a name in front of the loop, which `fmt` prints. The file has to declare the
type: a function of the same file or a provided one such as `string_lines` and
`text.split(",")` that returns a `Vec` or a `Map`. The call runs once.

A call takes the methods of the table above: `for (i, w) in
text.split(",").enumerate()`, `for w in text.split(",").rev()`. A block that ends
in such a call is a source too, and so is an `if` whose branches all end in one of
the same type. An imported function, and a block that ends in a name, still need
`let items: Vec<T> = …;`.

## What a loop yields

| Header | The item is |
| --- | --- |
| `for i in 0..n`, `range(…)`, and their reverse and step forms | an `i64`, or the type of the bounds: a `usize` for `0..v.len()` |
| `for x in v` over scalars, also `v.iter()` and `v.rev()` | a copy of the element |
| `for w in words` over a `Vec<string>`, also `.iter()` and `.rev()` | a `str`, a view of the text in the vector |
| `for p in parts` with `let parts = text.split(",");` or `string_lines(text)` | a `str`, because `parts` is a `Vec<string>` |
| `for (i, x) in v.enumerate()` | `i` is a `usize`; `x` is what `for x in v` gives |
| `for c in text`, `for c in text.chars()`, over a `string` or a `str` | a `char` |
| `for k in m`, `m.keys()`, `m.values()`, `for (k, v) in m` over a map | a copy of the key or value; text is a `string` that the body owns |
| `for row in rows`, `for borrow row in rows`, over records | the row is lent and is no value itself; `row.name` of a `string` field is a `str`, a scalar field is a copy |
| `for own item in iterator` | the element, owned by the body; the text field of a record is a `string` |

A map gives a `string` and a vector gives a `str` because a map is read through
functions that copy an entry, and a vector lends the text it holds. Neither
needs a conversion in most places:

- a `str` is copied where the file [declares a
  `string`](STRING-PLUS-V1.md#a-view-where-a-string-is-declared);
- a named `string` is lent to a `borrow str` parameter of a function or method
  of the file;
- `string_from_str(x)` is a copy of `x` for both.

`for borrow` over a `Vec<string>` is refused (`SPX-T284`), because `for w in
words` lends already.

## Loops of other languages that stay refused

A loop has no label. `break` and `continue` act on the nearest loop; the help of
`'outer:` and `outer:` names a function that returns, or a flag. The C header
`for (let i = 0; …)` and `for x of v` get help that shows the forms above.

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
imported function needs `let names: Vec<string> = split(line, comma);`; as a
direct source it keeps `SPX-T284` with help that shows this form.
Loops over the same vector may nest. A body that assigns `names`, as
`names.push(x);` and `names.sort();` do, is `SPX-T284`. Use `string_from_str(name)` for an owned copy. The length is read once. The owning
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
