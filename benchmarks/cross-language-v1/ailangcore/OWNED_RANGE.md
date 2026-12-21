# Owned range index

The [earlier example](range_index.spx) asked callers to keep two
same-typed maps in order. [The new program](owned_range.spx) keeps
them in one owned record. A call to `put` or `erase` consumes the
old index and returns the successor. Reads borrow the index. The
API covers integer keys 0 through 99,999. It does not change the
per-map limit or impose a type-level invariant on an arbitrary
record constructed elsewhere.

The bulk constructor populates the two segments privately before
returning the record. The example uses explicit successor bindings
for individual edits. Lookup selects the segment by key. Rank selection
uses the current lower length, so removing key 49,999 moves the first
upper key down one rank. The check removes key 50,000 next, repeats a
missing removal and then refills both segments. The final traversal
checks every key and value in sorted order, including the replacement
of the value for key 50,000 with −5.

## Reproduce the checks

Use existing compiler and Node executables, an existing private scratch
directory and the Python dependencies used by [map_pair.py](map_pair.py).

```sh
python3 -I -B benchmarks/cross-language-v1/ailangcore/owned_range.py \
  --compiler /absolute/path/to/semaprax --node /absolute/path/to/node \
  --scratch /absolute/path/to/scratch > /absolute/path/to/receipt.json
```

The driver checks canonical formatting and graph stability, builds native
and web Wasm artifacts and requires the independently calculated sum
9,999,799,995 on all three routes. The interpreter gets a 50-million-step
budget for this benchmark. A second private program attempts insertion
at 100,000. The interpreter and Wasm must report
`semaprax.contract.v1/1`. The native executable must exit 70 and name
the failed precondition, function and arguments.

The receipt includes tool and artifact hashes. Use
`--verify /absolute/path/to/receipt.json` for exact replay with the same
local tools. The results apply to the selected execution profiles and
inputs.
