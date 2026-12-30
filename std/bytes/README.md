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

## Find a single byte

`index_of(view, needle)` returns the first matching offset or `-1`.
`field_end(view, start, delimiter)` returns the first delimiter at or after
`start`, or the length of the view. Starting at the end is valid. Starting
past the end fails the precondition. All offsets are relative to the given
view, including when it is a subrange.

Both searches borrow the input and scan only the remaining bytes. They
use `byte_prefix_class` with the full byte range and two equal stops. On
hosted native targets the compiler can use one bounded `memchr` for a
nonempty window when offsets and differences fit. Other targets retain the
scalar result. No search needs an owned copy or a trailing NUL.

## Compare borrowed ranges

`equals` requires equal lengths before calling `starts_with`. Both
`starts_with` and `ends_with` reject a longer pattern and accept an empty
one. Each comparison reads matching windows of up to eight bytes with
`byte_read_le`, including a short final window. Both words must be present
and equal. No value is reserved for failure and no buffer is copied.

The first unequal window ends the comparison. A difference at the first
byte can therefore cost up to seven extra in-range byte reads on each
side. These operations remain unsuitable for secrets. On hosted little-endian
C targets with the required integer widths, a checked 2-, 4- or 8-byte
window uses one exact-size `memcpy` into a zeroed word. Other windows,
the portable C fallback and private Wasm assemble bytes individually.

Run the focused `byte_comparison_steps_and_selected_native_reads` test
with `--nocapture` to see interpreter steps for each triple of equality,
prefix and suffix calls, plus the selected operations in instrumented
native C at O0 and O2. The trace counts completed byte gets, word reads
and selected bytes, separating fixed-size copies from scalar iterations. These counts establish neither elapsed
time nor selection of a platform `memcmp`.
