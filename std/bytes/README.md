# Signed and strided byte reads

Each reader takes a borrowed byte view and returns one `i64`. Choose `le`
for little endian or `be` for big endian. For example, `read_i32_le`
interprets four bytes as a signed two's-complement word. Offset and index
are zero-based.

| Word | Width | Scalar | Indexed |
| --- | ---: | --- | --- |
| Unsigned 16 | 2 | `read_u16_le`, `read_u16_be` | `read_strided_u16_le`, `read_strided_u16_be` |
| Unsigned 32 | 4 | `read_u32_le`, `read_u32_be` | `read_strided_u32_le`, `read_strided_u32_be` |
| Signed 32 | 4 | `read_i32_le`, `read_i32_be` | `read_strided_i32_le`, `read_strided_i32_be` |
| Signed 64 | 8 | `read_i64_le`, `read_i64_be` | `read_strided_i64_le`, `read_strided_i64_be` |

`strided_layout(view, offset, stride, count, width)` checks the complete
layout. Stride and width must be positive. Empty layouts still require an
offset at or before the end. Nonempty layouts must contain every selected
word. Subtraction and division check the bound before any multiplication.
Indexed reads allow overlapping words and require an index below count.
Invalid layouts and indexes fail a checked precondition. Zero is ordinary
data. Signed conversion handles both endpoints without ever forming an
out-of-range unsigned intermediate.

See [the row examples](src/examples.spx) for tags, temperatures and IDs.
For owned vectors of packed or nonoverlapping fields, see the
[integer column example](../../examples/integer-columns/README.md).
