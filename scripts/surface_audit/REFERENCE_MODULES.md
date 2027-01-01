# Compare with the AILANG module list

AILANG v1.10.0 [lists 17 stable modules](https://github.com/sunholo-data/ailang/blob/v1.10.0/docs/docs/reference/stability.md).
This offline helper shows what SEMAPRAX offers for each one, what is missing,
and which document owns the gap. Run it from the checkout root.

```sh
tool=scripts/surface_audit/reference_modules.py
python3 -I -B "$tool"                      # all 17
python3 -I -B "$tool" std/map              # one module
python3 -I -B "$tool" --workflow encoding  # one kind of work
python3 -I -B "$tool" std/json --json      # full facts for tools
```

Workflows are `text`, `data`, `collections`, `numeric`, `error` and `encoding`.
An unknown module, or an inventory that no longer matches the checkout, exits 2
with the reason on stderr.

## Reading a row

- **reference** repeats the counts on the AILANG page. `unstated` means the page
  gives no benchmark count. It does not mean zero.
- **route** is `package` for bundled library declarations, `compiler` for
  compiler-owned operations only, and `package+compiler` for both.
- **importing files** counts `.spx` files under `examples/` that import a listed
  package. It excludes package examples, benchmarks and compiler-owned calls,
  so do not compare it with the AILANG count.
- **gate** names the test that owns the package. The helper does not run it.
- **gap** names missing scope and the document that owns it, not a person or a
  delivery date.

`std/result`, `std/map`, `std/iter` and `std/set` have no SEMAPRAX package. Their
operations are compiler-owned. All 17 rows cite a `.spx` example. The set
example can be run with `semaprax run scripts/surface_audit/set-example.spx`
and is intended to return `42`.

## What is checked

The [inventory](reference-modules.json) holds the reference counts, the mapping
and the gaps. The helper checks the pinned reference identity, all 17 names and
the cited counts. Status, profile, targets and import counts are read from the
checkout on each run. It refuses unknown stable IDs, compiler operations absent
from their cited document, examples without a textual call to a listed operation,
packages without an execution-matrix row, and missing gap owners. Example
checks are lexical, not proof that a call is reachable or was executed.

## Limits

- The mapping is by purpose. AILANG function signatures were not compared, so a
  row does not establish equivalence or a complete list of differences.
- Package status comes from the current catalog. This report changes no status
  and promises no stability; names and behavior can change during the beta.
- Declared targets are catalog metadata. Compiler-owned operations have no target
  list here; see their cited document.
- No compiler revision, backend result or timing is recorded. Run the named gate
  to get execution evidence.

```sh
python3 -I -B -m unittest discover -s scripts/surface_audit -p test_reference_modules.py
```
