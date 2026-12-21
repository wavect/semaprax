# Intersection and difference of sorted integer vectors

The [source module](src/sorted.spx) accepts two borrowed `Vec<i64>`
inputs. Both must be in nondecreasing order. A caller that needs to
recover from bad input can check `multiset.ordered` before calling.

| Stable ID | Copies of a value with counts L and R | Result capacity |
| --- | --- | --- |
| `multiset.intersection` | min(L, R) | smaller input length |
| `multiset.difference` | max(L − R, 0) | left input length |

For example, the intersection of `[-9, -9, 5]` and `[-9]` is `[-9]`.
The difference is `[-9, 5]`. The result owns its storage. The [example
caller](src/app.spx) reuses both inputs for the second operation.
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
expectations. Generated callers check both results and the original
inputs. Additional cases exercise full capacity, invalid order on each
side, and a compile-time use after move (`SPX-O101`). The verifier
also checks canonical formatting, stable IDs, borrow modes, contracts
and vector cleanup metadata.

The [private emitter](../../benchmarks/cross-language-v1/ailangcore/emit_entry.rs)
rechecks the Project before emitting native C and Core Wasm. The
[native allocation ledger](ledger.c) checks all payloads are freed on
success, contract rejection and four forced allocation failures. The
[Wasm host](wasm.mjs) tracks ownership through every push and drop
and executes successful modules twice. When a precondition fails, the
host checks status 9 and discards the aborted instance and handles.
That path provides no evidence of guest cleanup after a host exception.
The example defines no public vector ABI.
