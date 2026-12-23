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

The owning gate is `language::casts`.
