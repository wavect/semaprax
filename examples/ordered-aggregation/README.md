# Ordered aggregation

Import [the module](src/aggregation.spx) as in [the consumer](src/app.spx).
For example, inserting values 4 and 2 under the same key with the callback
`previous * 10 + value` gives 42. A first value of zero still counts as
present. The combiner runs only on later occurrences, in input order.

`build(keys, values, capacity, combine)` borrows parallel integer vectors.
It accepts up to 4,096 rows and a distinct-key capacity of 0 through 4,096.
After checking the lengths and limits, `build` skips distinct-key checks when
capacity covers the row count. Otherwise it checks keys in a temporary map
and stops on the first new key beyond capacity. The temporary map leaves
scope before the result map is built. No callback runs before validation
succeeds, and each update transfers the existing map to `map_set`.

| Status | Meaning | Returned map |
| --- | --- | --- |
| 0 | Complete | All aggregated entries |
| 1 | Unequal lengths or an out-of-range length or capacity | Empty |
| 2 | Too many distinct keys | Empty |

`transform(input, callback)` and `filter(input, predicate)` each borrow a
`Map<i64, i64>` and visit its entries in signed ascending key order. Both
pass the key and value, reserve up to the input length, and return a new
owned map with status 0. A checked failure in any callback aborts execution
before publication. The 4,096-row application limit applies to `build`.

Run `semaprax test examples/ordered-aggregation` for the consumer checks.
With `SPX` set to an absolute CLI path, run
`python3 -IB examples/ordered-aggregation/verify.py` for a sorted-list
reference and interpreter, native and WebAssembly checks. These cover
empty, sorted, reverse and repeated keys, shape and capacity refusals,
first insertion and callback failure. The private Web probe distinguishes
division by zero from overflow to detect a traversal starting at the first
inserted key instead of the lowest key. It repeats failures on one instance.

[Comparison with ordinary loops](../../benchmarks/cross-language-v1/ailang/collections/README.md)
quantifies the cost of checking capacity and the savings when every row fits.
