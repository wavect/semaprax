# Signed and strided byte reads

`read_i64_le` and `read_i64_be` read one signed two's-complement 64-bit
integer from a borrowed view. The complete eight-byte word must fit; a short
view or an out-of-range offset fails the checked precondition. The conversion
handles both signed endpoints without forming an out-of-range intermediate.

`strided_layout(view, offset, stride, count, width)` checks a complete set of
fixed-width fields within an existing view. Stride and width must be positive.
An empty set is valid when its starting offset is at or before the end of the
view. For a nonempty set, every selected word must fit. Overlapping fields are
allowed. Validation uses subtraction and division before any offset
multiplication, so large untrusted counts and strides cannot wrap into a valid
layout.

The four `read_strided_{u32,i64}_{le,be}` functions require a valid complete
layout and an index below count. They borrow the original view and return one
value without allocating or copying a column. Invalid layouts and indexes fail
the checked precondition; zero is an ordinary decoded value. The example walks
two interleaved rows. This is indexed access, not an array decoder or a claim
about the throughput of large files.
