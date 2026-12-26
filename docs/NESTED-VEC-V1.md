# Nested Vec v1

Audience: coding agents, compiler contributors and reviewers.

Status: focused local interpreter, native C11 and Core Wasm checks.

`Vec<Vec<T>>` is admitted for one Copy scalar `T`: `i64`, `i32`, `u8`, `usize`,
`char`, `f32`, `f64` or `bool`. Rows may differ in length.

## The one way to do each thing

| Task | Form |
| --- | --- |
| Create | `vec_with_capacity<Vec<i64>>(rows)`, then `vec_push<Vec<i64>>(grid, row)` |
| Count rows | `vec_len<Vec<i64>>(grid)` |
| Count cells of a row | `vec_row_len<Vec<i64>>(grid, r)` |
| Write a cell | `grid[r][c] = x;` |
| Read a cell | `vec_cell<Vec<i64>>(grid, r, c)` |
| Copy a row out | `vec_clone_at<Vec<i64>>(grid, r)` |
| Replace a row | `grid = vec_replace<Vec<i64>>(grid, r, row)` |
| Add row capacity | `grid = vec_reserve_owned<Vec<i64>>(grid, additional)` |
| Drop every row | `grid = vec_clear<Vec<i64>>(grid)` |
| Visit cells | `for r in 0usize..vec_len<Vec<i64>>(grid)`, then `vec_cell` |
| Consume rows | `for own row in vec_into_iter<Vec<i64>>(grid)` |

Every operation spells the element of the outer vector, which is the row type.

```semaprax
module app.grid;

@id("app.sum")
fn sum(grid: borrow Vec<Vec<i64>>) -> i64
{
    let mut total = 0;
    for r in 0usize..vec_len<Vec<i64>>(grid) {
        for c in 0usize..vec_row_len<Vec<i64>>(grid, r) {
            total = total + vec_cell<Vec<i64>>(grid, r, c);
        }
    }
    total
}

@id("app.main")
fn main() -> i64
{
    let mut grid = vec_with_capacity<Vec<i64>>(2usize);
    grid = vec_push<Vec<i64>>(grid, vec_of<i64>(1, 2));
    grid = vec_push<Vec<i64>>(grid, vec_of<i64>(3));
    let mut row = vec_clone_at<Vec<i64>>(grid, 0usize);
    row = vec_set<i64>(row, 1usize, 38);
    grid = vec_replace<Vec<i64>>(grid, 0usize, row);
    sum(grid)
}
```

`grid[r][c] = x;` and `grid[r][c] += x;` change one cell of a `let mut` name. Each
copies the row, changes the copy and replaces the row, as `main` does, so it costs
the length of the row: there is no in-place cell write. The indexes are evaluated
before `x`, and an index out of bounds fails with `semaprax.vec.v1` code 2. Write a
loop over many cells of one row as `main` does, or keep one flat `Vec`.

To build rows in a loop, return each row from a helper and push it:
`grid = vec_push<Vec<i64>>(grid, make_row(i));`. A loop body may also construct
a vector of an admitted element type directly.

A record field and a two-case outcome may hold a nested vector under the same
rules as `Vec<string>`. A row that needs more than its cells is a record with a
[vector in a field](OWNED-LEAF-COLLECTIONS-V1.md#records-that-own-a-vector).

## Rules

- A row is one owned leaf of the outer vector, stored and settled by the path
  that already owns `string` elements
  ([Owned Leaf Collections v1](OWNED-LEAF-COLLECTIONS-V1.md)). `vec_push` and
  `vec_replace` consume the row. Dropping, clearing or replacing settles each
  row exactly once.
- `vec_into_iter` moves the rows into the iterator. The row of a pass belongs to
  its binding. `break`, `return`, a failure and an unused iterator release every
  row that was not visited, exactly once.
- `vec_cell` and `vec_row_len` borrow the named outer vector for the call. They
  copy one scalar or one length and never clone, allocate or renew an owner.
  The row bound is checked before the column bound.
- A row is never lent out, so no view of a row can outlive the outer vector.
- `vec_clone_at` keeps the row's length and capacity.
- The outer capacity is at most 8192 rows; a row holds what
  a vector of its scalar [holds](OWNED-BOUNDED-VEC-V1.md#how-much-a-vector-holds).
- Failures use `semaprax.vec.v1`: code 1 for a push beyond capacity, code 2 for
  an index out of bounds, code 3 for a refused allocation.
- No engine limits the number of live vectors. The 256-frame call depth bounds
  them, and native C11 derives the size of its table from that: 64 entries, or
  more for a program whose calls can hold more. A row at rest inside a nested
  vector needs no entry; a row moved or copied out does.

Programs that use a nested vector select prelude contract
`semaprax.prelude.v20`. Every other program keeps its earlier contract, runtime
text and Wasm imports.

## Refused

`vec_get`, `vec_set` and `vec_reserve_exact` on rows report `SPX-T281` and name
the form above. Sorting rows, deeper nesting and rows of `string`, `Bytes` or
records are refused; keep one flat `Vec` and compute the index.
`for row in grid` reports `SPX-T284` with the indexed form.

## Verification

`tests/owned_data/owned_leaf_vec/nested_vec.rs` compares results and failures
across the interpreter, native C11 and strict Core Wasm, including owner
settlement, every scalar cell type, formatting and refusals.
