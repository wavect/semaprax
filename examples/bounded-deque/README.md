# Bounded i64 deque

[The library](src/deque.spx) is pure SEMAPRAX. [The FIFO example](src/app.spx)
imports it by stable ID and returns 42. [The project test](src/tests.spx)
mixes a stack and a FIFO on the same storage.

```sh
semaprax run examples/bounded-deque
semaprax test examples/bounded-deque
```

To reuse it, include `src/deque.spx` in the sources of an
`owned-data-api.v1` Project and import the functions as in the example.
Treat the returned `Vec<i64>` as opaque. The type system enforces ownership,
but cannot distinguish this layout from an arbitrary vector.

- Construct with `new(cap)` for a `usize` capacity from 0 through 8190.
  All requested slots are usable. A larger capacity fails the precondition.
- For FIFO, enqueue with `push_back(q, value)`. To dequeue, check
  `!empty(q)`, read `front(q)`, then take the new owner from `pop_front(q)`.
  For a stack use `back` and `pop_back` instead. `push_front` prepends.
- Every push or pop consumes the old owner, even on rejection. A push
  when full or pop when empty returns the unchanged state. Check `full` or
  `empty` before moving to distinguish rejection. Capacity zero is both.
- `size`, `capacity`, `empty`, `full`, `front`, `back` and zero-based
  `at(q, index)` only borrow. Reading an empty end or indexing outside
  the logical size fails a precondition. Every i64 is valid data.

## Costs and limits

[Bounded Vec](../../docs/OWNED-BOUNDED-VEC-V1.md) permits 8192 cells. Two
hold the size and head. Construction initializes all cells once in linear
time. Logical index `i` maps to cell `2 + (head + i) % cap`. Guards exclude
zero capacity before any remainder operation. A pop leaves the removed bits
in a reusable slot, so this example offers no secure erasure.

After initialization every operation takes constant work. A successful
back push writes two cells, a front push three, a front pop two and a back
pop one. Rejections write none. No operation shifts elements or grows the
vector. The example uses explicit ownership transfers between calls. It
does not extend the compiler's loop-carried Vec rules.

## Focused verification

From the repository root, with `SPX` set to the CLI executable, `SPX_RLIB`
to a matching built `libsemaprax.rlib` or `deps/libsemaprax-*.rlib` file,
and `TMPDIR` to an existing scratch directory, run the following command.
It uses Python 3, rustc, a C11 compiler and Node.

```sh
python3 examples/bounded-deque/verify.py
```

The verifier checks formatting, graph identities, ownership modes, vector
operations and a moved-owner refusal (`SPX-O101`). It compares every logical
element after 61 operations against Python's `collections.deque`, including
both i64 extremes, rejections and repeated wraparound in both directions.
A separate case fills all 8190 slots, rejects both full pushes and reuses a
slot. It samples the ends and middle because scanning the entire deque after
that fill exceeds the default Project interpreter step budget. The interpreter
also checks the invalid constructor and read preconditions.

The same generated callers run through the Project interpreter, native C11
at `-O2` and Core Wasm. The [private emitter](../../benchmarks/cross-language-v1/ailangcore/emit_entry.rs)
checks the Project before emitting both targets. [The Node fixture](wasm.mjs)
provides the private scalar Vec imports and checks handle turnover, write
counts and disposal on two invocations. These are local backend checks.
This Project has no public Web exports or native executable publication route.
