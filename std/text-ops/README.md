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

Targets are the interpreter, native C11 and Core Wasm. A project's public Web
or npm export cannot call these functions: its closure must be free of
contracts and recursion (`SPX-J113`). A standalone `build <file> --target web`
has no such rule.

`split` cannot be called inside a `while` loop (`SPX-T252`); call it outside
and reuse the vector. No other function has that restriction.

The interpreter spends steps in proportion to the text: about 80 per byte for
`count`, 180 for `to_ascii_upper` and 230 for `split`. Its default budget of
1,000,000 steps therefore ends near 4 KiB for case mapping and splitting; a
refused `run` names the `--max-steps` value to use.
