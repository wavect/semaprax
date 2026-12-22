# Multiset operations on sorted integer vectors

The [source module](src/sorted.spx) accepts two borrowed `Vec<i64>`
inputs. Both must be in nondecreasing order. A caller that needs to
recover from bad input can check `multiset.ordered` before calling.

| Stable ID | Copies of a value with counts L and R | Result capacity |
| --- | --- | --- |
| `multiset.intersection` | min(L, R) | smaller input length |
| `multiset.difference` | max(L − R, 0) | left input length |
| `multiset.union` | max(L, R) | exact output length |
| `multiset.symmetric_difference` | absolute difference between L and R | exact output length |

For example, the intersection of `[-9, -9, 5]` and `[-9]` is `[-9]`.
The difference is `[-9, 5]`. Union keeps both copies of −9, while symmetric
difference keeps one. Each result owns its storage. The [example
caller](src/app.spx) reuses both inputs for all four operations.
To reuse the functions, include the module in an `owned-data-api.v1`
Project and import the desired functions by stable ID.

The `multiset.select` precondition checks both input orders before allocating
the result. Each iteration advances at least one cursor. A match advances
both, so a right-hand occurrence can consume only one left-hand occurrence.
The order check and merge take O(n + m) time with constant auxiliary space
apart from the result. Capacity stays within the [8,192-element Vec
limit](../../docs/OWNED-BOUNDED-VEC-V1.md), even if the combined input
length exceeds that limit. The result-length postcondition is checked
before publication.

The [Kōdo v020 comparison](../../docs/KODO-SIXTH-REVIEW.md) merges all
occurrences from both inputs. Union and symmetric difference instead need
space for the unmatched occurrences and, for union, one copy per matched
pair. For sorted inputs, `multiset.combined_len(left, right, keep_equal)`
calculates this size without allocating. Pass `true` for union and `false`
for symmetric difference. A caller can use this count to handle overflow
before requesting the result.

`multiset.combine` checks both orders and the computed size before allocating.
For example, the union of 8,192 ones and one more one fits exactly. Replacing
the second input with a zero would need 8,193 slots, so the precondition
fails. Each pass takes linear time and constant auxiliary space. The
postcondition compares the actual length with the count before publication.

## Run the example

From the repository root, use a checked compiler and private scratch
directory. The example returns 42.

```sh
"$SPX" test examples/sorted-multiset
"$SPX" run examples/sorted-multiset
```

## Cross-check the results

Set `SPX` to an absolute compiler path, `SPX_RLIB` to the matching
`libsemaprax-*.rlib` in the same private build's dependency directory,
and `TMPDIR` to an absolute scratch directory. The [verifier](verify.py)
uses Python 3, rustc, a C11 compiler and Node.

```sh
export SPX SPX_RLIB TMPDIR
python3 -I -B examples/sorted-multiset/verify.py
```

Python's `Counter` supplies independent element and multiplicity
expectations. Generated callers check all four results and the original
inputs. Additional cases exercise full capacity, one-element overflow,
invalid order on each side and a compile-time use after move (`SPX-O101`).
Only the four new boundary programs request two million interpreter
steps to include input construction, the contracts and output checks.
The verifier also checks canonical formatting, stable IDs, borrow modes, contracts
and vector cleanup metadata.

The [private emitter](../../benchmarks/cross-language-v1/ailangcore/emit_entry.rs)
rechecks the Project before emitting native C and Core Wasm. The
[native allocation ledger](ledger.c) checks all payloads are freed on
success, contract rejection and six forced allocation failures. The
[Wasm host](wasm.mjs) tracks ownership through every push and drop
and executes successful modules twice. When a precondition fails, the
host checks status 9 and discards the aborted instance and handles.
That path provides no evidence of guest cleanup after a host exception.
The example defines no public vector ABI.
