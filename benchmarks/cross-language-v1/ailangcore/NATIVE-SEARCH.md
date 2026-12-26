# Replay native String search (#3164)

Use two trusted `native.c` captures from `search_capture.rs`, generated with
the same [operand fixture](../../../tests/language/string_operand_reads.rs)
and each revision's own SEMAPRAX library. The [driver](native_search.py)
compiles and runs both captures. Set `scratch` to an existing writable
directory and run from this directory with Python 3.10+ and Clang on a
POSIX host.

```sh
TMPDIR="$scratch" python3 -IB native_search.py \\
  "$scratch/before/native.c" "$scratch/after/native.c" > "$scratch/native.json"
```

Pass `--clang /absolute/path/to/clang` to select the compiler. Record the
two SEMAPRAX revisions alongside the receipt. It identifies the C inputs,
driver, [timing harness](native_search.c) and workload stream by SHA-256.

Both captures compile serially with the same C11 flags. Eleven rounds
alternate which executable runs first, starting with the earlier revision.
Each process measures every case in the same order. Four untimed warmup
calls precede each block. A volatile function pointer forces a fresh
dispatch on every iteration. Each result must match Python's byte search
and every `find` must succeed. The timer includes dispatch and result
checks. It excludes compilation, process startup, input copies, owner
construction, drops and reporting.

`find_owner` reads both lengths from native String headers. `find_view`
passes both lengths directly. Both call `spx_string_find_v1` from zero.
The two `contains` cases use the respective owner and span helpers.
The [Web study](STRING-SEARCH.md) supplies the repeated-prefix shapes.
Text lengths are 4, 8 and 16 KiB, filled with `é`. The quarter-length
needle ends in `ê`. Only the late-hit text also ends in `ê`. Two controls
exercise a small JSON key search and an immediate hit in a 16 KiB value.

`blockNs` records raw monotonic nanoseconds for each block of eight calls
or 16,384 calls for each control. `beforeNs` and `afterNs` divide the
median block time by that row's repetitions. Inspect the controls for
regressions alongside misses and late hits. These are local native helper
costs. They establish neither whole-program speedups nor complexity bounds.
