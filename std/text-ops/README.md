# Everyday text functions

Partial alloc-tier package `std.text.ops`. It adds suffix tests, counting,
replacement, ASCII case mapping, repetition, padding, trimming and field
splitting to the borrowed predicates of `std.text`. Its `api` list in
`std/packages.json` names the supported functions.

Use it from an `owned-data-api.v1` project with `std.text.ops = "^0.1.0"` in
`[dependencies]`. [examples.spx](src/examples.spx) is a complete consumer. Text
arguments are `borrow str`; pass `str"..."` literals, or bind
`string_as_str(owner)` to a name first.

Each source function states its own edge behaviour and preconditions.
Positions and lengths are UTF-8 bytes, except the padding width, which counts
Unicode scalar values. Case mapping and whitespace are ASCII only.

Targets are the interpreter and native C11. Core Wasm is not claimed: the web
package route refuses the `Vec` imports behind `split` and `join` (`SPX-W131`),
and the library conformance host serves no owned-String imports.

`split` cannot be called inside a `while` loop (`SPX-T252`); call it outside
and reuse the vector. No other function has that restriction.
