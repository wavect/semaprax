# Casts v1

Status: implemented parse-level normalization with focused local source, graph, interpreter and native C11 evidence.

Audience: language users, agent authors, and compiler contributors.

`value as T` spells the conversion function for the type of `value`. Canonical
text prints the function.

| From | To | Functions |
| --- | --- | --- |
| `i64` | `f64`, `usize`, `u8`, `char` | `f64_from_i64`, `usize_from_i64`, `u8_from_i64`, `char_from_i64` |
| `usize` | `i64`, `f64`, `u8` | `i64_from_usize`, then `f64_from_i64` or `u8_from_i64` |
| `f64` | `i64`, `usize` | `i64_from_f64` (truncates toward zero), then `usize_from_i64` |
| `u8` | `i64`, `usize`, `char`, `f64` | `i64_from_u8`, `usize_from_u8`, `char_from_u8` |
| `i32` | `i64`, `f64`, `usize` | `i64_from_i32`, then the `i64` conversion |
| `char` | `i64`, `usize` | `i64_from_char`, the Unicode scalar value, then `usize_from_i64` |

- **Checked.** A value that does not fit fails as it does in the function.
  `300 as u8` never wraps, unlike in C or Rust.
- **Declared types only.** The operand is a literal, a declared or counted name,
  arithmetic over those, a call whose result type is declared, compiler
  functions included, or an element `t.0` of a tuple whose type the source
  shows. A traversal `at` index is a `usize`, the item of a loop over a declared
  scalar `Vec<T>` is a `T`, and the name `Some(name)` binds has the scalar type
  of a value declared as an `Option`. For any other operand, such as a `Result`
  payload, `SPX-P106` asks for a typed binding.
- A cast to the operand's own type changes nothing. Any other pair is refused.
- `as` binds tighter than `*` and looser than unary `-`.

## Without `as` and without `usize`

Where the declarations around a value already say which of the two counts it is,
neither has to be written:

- A literal without a suffix is a `usize` where it is the other operand of a
  `usize`, a `usize` parameter of a function of the file or of the compiler
  (`arg_utf8(0)`), a declared `usize` binding, result or assignment target, or the other bound of a range: `i + 1`, `for i in
  0..v.len()`.
- A `usize` name, field or call is converted with `i64_from_usize` where an
  `i64` is declared: a result, a parameter, a binding, or the other operand of
  an `i64` that is not itself a literal.

The declarations also type what a choice gives. `match string_to_i64(w) { Some(n)
=> … }` binds an `i64`, and so for every scalar payload of an `Option`, a `Result`
or a variant of the file, and for a `string` that the arm owns. A `let` without a
type whose value is a `match` or an `if` has the type that every branch with a
value certainly has; a branch that leaves has none.

A field counts as declared where the file declares its record: a field of a name,
of the item of a loop over records, or of `rows[i]`. So `sale.count as f64` is a
conversion, `counts[sale.day]` takes an `i64` field, and the rows of
`let ranked = vec_sort_by<Sale>(sales, "count:desc");` are known as `Sale`.

Only a name, field or call is converted, so no arithmetic changes its type:
`let x: i64 = v.len() - 1;` stays refused, and each overflow and range check is
the one the printed form shows. The other direction, `i64` to `usize`, can fail,
so the parser writes it only for the [index of a list](LIST-SYNTAX-V1.md#rules-of-the-functions),
which can fail already. A `usize` binding, parameter, result or capacity needs
`as usize`, and the refusal names `usize_from_i64`. Where a type is not declared in the file, such as an imported
function, nothing is inferred.

The owning gates are `language::casts` and `language::inferred_spellings`.
