# Returned View Diagnostics v1

Local focused tests cover unsupported borrowed-result signatures.

Audience: language users, tool authors and compiler contributors.

Six focused [source tests](../tests/cleanup_backends/shared_loan_source.rs)
passed on macOS, including ambiguous shadowing and returning an owned copy.
For a local `view_` helper that selects one of up to two named byte slices,
the [inline projection](INLINE-BYTE-VIEWS-V1.md) forms the result in the
caller automatically (#3987, #4177).

Outside that subset, a function cannot return a view. `-> str` is `SPX-O116` and `-> Slice<u8>` is
`SPX-T264`. Both stand on the signature. They now also show where the view comes
from, as related locations:

| Returned view | Locations |
|---|---|
| borrows one owner | the returned expression, then the declaration of the owner |
| borrows several owners | the returned expression of two of them, those that end first |
| has no owner that the walk knows | none |

The label of the returned expression tells the two cases apart:

- ``this result borrows `copy`, which ends when the function returns``: the owner
  is a local or an owning parameter, so the view would dangle. Return an owned
  value, such as `bytes_copy(view)`.
- ``this result borrows parameter `text`, which outlives the call``: the view
  would not dangle, but no signature can state the relationship yet. Let the
  caller form the view, or return an owned value.

```text
fn f(input: borrow Slice<u8>) -> Slice<u8> {
    let copy = bytes_copy(input);        // `copy` is declared here
    let view = bytes_as_slice(copy);
    view                                 // this result borrows `copy`, which ends …
}
```

## What is followed

Immutable view names, `string_as_str`, `str_as_bytes`, `bytes_as_slice`,
`array_as_slice`, `byte_range`, `vec_str_at`, `vec_field`, fields of an owner,
blocks, `if` and `return`. Each expression is visited once, without
recursion.

## Limits

- Code, message, help, primary span and the six-field JSON row are unchanged. The
  human output and the additive `related` JSON member show the locations. At most
  two appear, and one on the line of the refusal is dropped, so a function on one
  line shows none.
- Functions containing a `match`, a `for` loop or repeated names in one scope
  receive no inferred locations. The walk is bounded to 4096 expressions,
  256 scopes and 1024 local names.
- A view from a call to another function, a host operation, a `match` binding, a
  loop item, a mutable name, a `shared` parameter or a literal adds no location.
  Nor does an owner that an `if`, a `match` or a block selects.
- There is no syntax for an input-to-result relationship, no general lifetime
  inference across functions or packages, no exclusive loan, and no change to HIR, the
  graph, exported interfaces, host adapters or a backend.
- The [Shared Loan Plan](SHARED-LOAN-PLAN-V1.md) owns loans inside one function
  and its `SPX-T265` refusals, which this does not change.

Regressions: `cleanup_backends`, module `shared_loan_source`.
