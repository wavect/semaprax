# Checked array views

The focused package checks passed locally on the interpreter, native C11 and
Core Wasm. The separate f64 vector example ran on interpreter and C11.

`std.array.view` reads a numeric array through a layout of up to three axes.
Transposing, selecting with a stride and repeating a row change only the
layout. No element is copied and the package allocates nothing.

Add `std.array.view = "^0.1.0"` under `[dependencies]` with the
`owned-data-api.v1` profile. See [the example](src/examples.spx).

## The view and its data stay separate

`View` is a Copy record of seven `usize` fields: an offset, three extents
(`depth`, `rows`, `columns`) and their strides. Offsets and strides count
elements. Give unused axes an extent of one.

A view contains no data, pointer or loan, so it cannot dangle. Each read takes
the borrowed data again and checks the complete layout against its current
length. A view kept after its data is gone can only be applied to other live
data, where the same check runs. While a `Slice<u8>` is in use, the compiler
refuses to replace or move its owner (`SPX-T265`).

## Operations

| Function | Result |
| --- | --- |
| `dense(length, depth, rows, columns)` | Layout of consecutive elements, last axis fastest |
| `from_layout(length, view)` | The authored layout, after checking it |
| `admitted(length, view)` | Whether every position is below `length` |
| `repeats(view)` | Whether a nonempty view has an axis longer than one with a zero stride |
| `transpose(view)`, `permute(view, first, second, third)` | Reordered axes |
| `compatible(left, right)`, `common(view, other)` | Shape check, and the first view in the common shape |
| `broadcastable(view, ...)`, `broadcast(view, depth, rows, columns)` | Shape check, and repeated axes of extent one |
| `position(length, view, plane, row, column)` | Checked element position for any storage |
| `elements(data)`, `read_i64(data, view, plane, row, column)` | Packed little-endian `i64` access |
| `add_at`, `subtract_at`, `multiply_at` | One element of a broadcast operation |
| `sum_products(left, left_view, right, right_view)` | Sum of all broadcast products |

Two extents are compatible when they are equal or one of them is one. An extent
of zero pairs with zero or one and gives an empty result.

The readers take `borrow Slice<u8>` because that is the language's only slice
type. For a `Vec<f64>` or another Copy scalar vector, use the position directly:
`vec_get<f64>(values, position(vec_len<f64>(values), view, 0usize, row, column))`.

## Limits and failures

- A shape has at most 1,048,576 logical elements, counting repeated ones. This
  bounds `sum_products`. Each extent has the same limit, even in an empty shape.
- `admitted`, `compatible` and `broadcastable` return false for every invalid
  input. They bound strides by division, so large values cannot overflow.
- Other functions fail `semaprax.contract.v1` for a bad layout, shape or index.
  Byte data must be a whole number of eight-byte words.
- `from_layout` refuses a repeated axis in a nonempty view, which must come from `broadcast`. Empty views have no repeated elements.
  Nonzero strides may still overlap. That is harmless here because no function
  writes through a view.
- `add_at`, `subtract_at`, `multiply_at` and `sum_products` use checked `i64`
  arithmetic and fail on overflow.
- Each single read checks its layout again. Prefer `sum_products` for a whole
  reduction, which checks both layouts once.

Negative strides, more than three axes, writable views, a callback for each
element, other packed widths and SIMD lowering are Missing.

## Allocation comparison

`array_view_broadcast_allocates_nothing_unlike_an_explicit_copy` repeats one row
of 32 words over 16 rows. It counts calls to the C allocator in the generated
native program at `-O0` and `-O2`. Both optimization levels produced the same
sum. Locally the view made zero allocations and the explicit copy made one
4,096-byte allocation. This comparison measures native allocations only.
