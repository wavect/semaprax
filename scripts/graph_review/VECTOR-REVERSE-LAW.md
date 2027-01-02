# Prove vector reversal

Status: standalone, opt-in local checker. It is not part of the embedded
`semaprax verify --contracts` command and grants no authority.

[vector_reverse_law.py](vector_reverse_law.py) inspects one generic function
at `Vec<i64>` in the compiler's checked graph. It proves that the result has
the input length and that every output index `k` holds input element
`n - 1 - k`, or it replays an input with the wrong order.

Use absolute paths for a trusted Python with `z3-solver==5.5.0.0`, the
compiler and an existing private scratch directory.

```sh
"$PYTHON" -I -B scripts/graph_review/vector_reverse_law.py turn.spx \
    --template demo.turn.vec_reverse --compiler "$SPX" --scratch "$TMPDIR" > "$TMPDIR/turn.json"
"$PYTHON" -I -B scripts/graph_review/vector_reverse_law.py turn.spx \
    --template demo.turn.vec_reverse --compiler "$SPX" --scratch "$TMPDIR" --replay "$TMPDIR/turn.json"
```

`--template` takes a stable ID. In `module demo.turn;`, `values.reverse()`
expands to `demo.turn.vec_reverse`. If the file declares its own
`vec_reverse`, the method calls that function, so pass its `@id` instead.
The checker lists the call sites of the selected instance.

| Exit | Meaning |
| --- | --- |
| 0 | proved in the stated scope |
| 3 | refuted by a replayed input |
| 4 | incomplete: unsupported body, missing `i64` instance or solver uncertainty |
| 2 | refused: bad input, tool failure, drift or stale receipt |

`--replay` regenerates the report and compares every byte. Source, compiler,
Python, Z3 and checker changes therefore invalidate a receipt.

## What is proved

The [shape check](vector_reverse_shape.py) ignores names. It accepts only the
move of the owned input, the two cursors, the guard `low + 1 < high`, two
reads, two crossed writes and the returned owner. It reads the initial `low`
and both cursor steps from the graph, so a wrong cursor reaches the proof.

For each length `n` from 0 through 16,777,216, the induction maintains
`low + high == n` and `low <= high`. Elements outside `low..high` are already
reversed and those inside are unchanged. The obligations cover:

- an empty vector never enters the loop, so nothing is subtracted from zero
- entry, one complete swap and exit, for an arbitrary index
- cursor arithmetic within 32-bit `usize`, nonnegative subtraction and all indices
- a strictly decreasing `high - low`
- length and the complete index relation at exit
- reversing twice gives the input, derived only from those two facts

A failed obligation alone is not a counterexample. The checker runs the
inspected loop on distinct elements up to length eight, then requires the
interpreter to return the same length and elements for the reported input. A proved
loop is also run on empty, singleton, repeated and non-symmetric vectors.

Reversed ends are not enough. With `low = low + 2usize`, `[1, 2, 3, 4]`
becomes `[4, 2, 3, 1]`: length and both ends satisfy reversal, the
interior does not.

## Assumptions and limits

- The input vector exists. The loop itself requests no new vector, and the proof
  says nothing about memory use.
- The compiler's ownership and cleanup checks are trusted, as are its graph and
  the meaning of `vec_len`, `vec_get` and `vec_set`. In particular `vec_set`
  keeps the length and all other elements.
- Termination is proved for the loop. Enough interpreter fuel is assumed.
- Only `i64` in a single module file is covered. `vec_reverse_string`, other
  element types, Projects and equivalent loops of another shape are not.
- The proof does not verify the callers or a backend. The test compares fixed
  inputs on the interpreter, native C11 and Core Wasm.

## Test

```sh
SPX=/absolute/semaprax TMPDIR=/absolute/scratch \
    "$PYTHON" -B scripts/graph_review/test_vector_reverse_law.py
```

Without `SPX` only the induction tests run. The Core Wasm comparison needs
`node` on `PATH`; it is skipped together with the native one otherwise.
