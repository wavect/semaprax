# Compare with the AILANG module list

AILANG v1.10.0 [lists 17 stable modules](https://github.com/sunholo-data/ailang/blob/v1.10.0/docs/docs/reference/stability.md).
This offline helper shows what SEMAPRAX offers for each one, what is missing,
and which document owns the gap. The [generated comparison](REFERENCE-COVERAGE.md) links to the operations
used by the support desk, field-work app and release inspector. Run the
following commands from the checkout root.

```sh
tool=scripts/surface_audit/reference_modules.py
python3 -I -B "$tool" --help               # status and application scope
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

## One program across all 17 rows

[reference_workflow](reference_workflow/src/core.spx) is an order intake. It
reads a batch limit from `intake.env` and one JSON order per line from standard
input. It rejects malformed, invalid, repeated and excess orders, totals the
rest by UTC day, prices the cartons and prints a report. It exits 1 if its own
counts and totals do not reconcile or the report write is short, and 2 for
invalid settings.

The driver runs the same inputs on the interpreter, a native executable and
Node.js Wasm, and compares output and status. It needs `clang` and `node`, and
skips without `SPX`. On success it prints hashes of the compiler and sources
and the tool versions. Keep that line with the Git revision as evidence.

```sh
SPX=/absolute/semaprax TMPDIR=/absolute/scratch \
  python3 -I -B -m unittest discover -s scripts/surface_audit -p test_reference_workflow.py
```

Five inputs passed on macOS arm64 with the interpreter, native Apple Clang
21.0.0 and WebAssembly on Node.js 24.15.0. These covered mixed orders,
empty input, the line limit, invalid settings and invalid UTF-8. The
[run record](reference-workflow-macos.json) identifies the optimized
compiler and exact project files. Eight offline inventory and report checks passed.

- Each row is touched by at least one listed operation. That does not cover the
  row's other operations.
- `std/fs` uses the compiler-owned `file_read_text`. A Project without a profile
  cannot call `std.fs.read`, and the Web target cannot write files.
- `std/env` validates an assignment read from a file. No host environment is read.
- The clock only decides whether the newest order is due, so output is stable
  while the host clock is past March 2024. Node.js gets a fixed time.
- Random sampling is seeded from the order total. No host randomness is used.
- At most 256 lines and 64 accepted orders. Identifiers and quantities are
  integers from 1 to 1000. Input that is not UTF-8 fails the run.
- A missing `intake.env` and browsers are not tested.

## What is checked

The [inventory](reference-modules.json) holds the reference counts, the mapping
and the gaps. The helper checks the pinned reference identity, all 17 names and
the cited counts. Status, profile, targets and import counts are read from the
checkout on each run. It refuses unknown stable IDs, compiler operations absent
from their cited document, examples without a textual call to a listed operation,
packages without an execution-matrix row, missing gap owners, and a combined
program that does not call the operations listed for it. Example
checks are lexical, not proof that a call is reachable or was executed.

The [application inventory](reference-applications.json) names core
operations and sources for the three applications. It quotes their evidence
in four required groups:

- `measurements` are historical numbers from a recorded run.
- `local_checks` are recorded passes on one machine, usually with synthetic data.
- `limits` are what the application does not do.
- `open_evidence` is what no recorded run shows, such as a pilot, a hosted
  deployment or a physical device.

The JSON report and the Markdown generator use the same validated rows.
A removed declaration, call, hook or quotation fails the report. Quotations
must match the source exactly, apart from line breaks and repeated spaces.
A match shows that the source still says so, not that the claim is true.

The [stream verifier](../../examples/release-inspector/stream/README.md)
checks pinned archives with bounded working memory, including the members of
a TAR.GZ. It still lacks streaming ZIP structure checks.

## Regenerate the comparison

Run this after changing an inventory or a quoted source. The temporary file
keeps the old report if validation fails.

```sh
(
  set -eu
  dir=scripts/surface_audit
  new=$(mktemp "$dir/.coverage.XXXXXX")
  trap 'rm -f "$new"' EXIT
  python3 -I -B "$dir/reference_modules.py" --markdown > "$new"
  cat "$new" > "$dir/REFERENCE-COVERAGE.md"
  python3 -I -B "$dir/reference_modules.py" --markdown | cmp - "$dir/REFERENCE-COVERAGE.md"
)
```

## Limits

- The mapping is by purpose. AILANG function signatures were not compared, so a
  row does not establish equivalence or a complete list of differences.
- Package status comes from the current catalog. This report changes no status
  and promises no stability; names and behavior can change during the beta.
- Declared targets are catalog metadata. Compiler-owned operations have no target
  list here; see their cited document.
- The recorded results cover the combined consumer. Other examples and
  individual package gates need their own runs.

These offline tests also compare the saved application section with the
generator. They do not compare the catalog digest or the module rows.

```sh
python3 -I -B -m unittest discover -s scripts/surface_audit -p test_reference_modules.py
```
