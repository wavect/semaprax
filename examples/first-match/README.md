# First matching element

Status: reusable source example for `Vec<i64>`. It is not part of `std`.

[The library](src/search.spx) finds the first element that a pure predicate
accepts. [The entry](src/app.spx) imports it with a predicate from
[another module](src/records.spx), and [the tests](src/tests.spx) cover
duplicates, absence, an empty vector, reuse and a failing tail.

```sh
semaprax run examples/first-match
semaprax test examples/first-match
```

`run` prints `1140`: a leading 1, position 1, four elements still readable, and
0 for the second list, which has no match.

## Use

Add `src/search.spx` to the sources of a Project without a `profile` and import
`first.search.find-index`.

`find_index(values, matches)` borrows the vector and returns `Option<usize>`.
`None` means that every element was inspected and none matched, so position 0
and absence never share a value.

The predicate runs at most once per position, from the left, and never after the
first match. In `[50, 4, 0]`, `100 / size > 20` holds at position 1 and the
division by zero at position 2 does not happen. If the predicate fails before
any match, the whole search fails. That is not reported as absence.

## Limits

- Only `i64` elements and a `fn(i64) -> bool` without effects. Generic element
  types, owned elements and effectful predicates are not provided.
- There is no variant that returns the element. Read it with
  `vec_get<i64>(values, at)`.

[The first-match checker](../../scripts/graph_review/FIRST-MATCH-LAW.md) proves
the position for this loop and lists its assumptions.
