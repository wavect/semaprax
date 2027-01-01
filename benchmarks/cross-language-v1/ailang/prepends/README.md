# How much text does a prepend copy?

Building a string by placing each new piece at the front copies the entire
previous result at every step in these programs. When the pieces can be
visited in reverse, the same output can be built by appending. The
[opt-in lint](../../../../docs/LINT-V1.md#repeated-text-prepends) identifies
the first shape and leaves the decision to the author.

## Equal output with different traversal orders

[The driver](measure.py) cycles through three distinct nine-byte pieces,
once with ASCII and once with multibyte UTF-8. One program visits indexes
in ascending order and appends. The other visits them in descending order
and prepends. Python constructs the expected output independently and
checks every byte on every trial. The order change is safe here because
the pieces are fixed and there are no effects in the loop.

The table gives median elapsed milliseconds for ASCII in fresh processes.
Each cell lists append followed by prepend. The last column times just
the Web Wasm entry call after instantiation.

| Pieces | Output bytes | Interpreter | Native | Node with Web Wasm | Web entry |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 0 | 0 | 21.61 / 20.96 | 4.38 / 5.31 | 65.11 / 63.79 | 0.67 / 0.67 |
| 1,024 | 9,216 | 24.74 / 25.47 | 2.12 / 2.32 | 64.59 / 64.11 | 0.80 / 0.93 |
| 4,096 | 36,864 | 33.03 / 37.23 | 2.06 / 3.41 | 63.88 / 65.76 | 0.96 / 2.07 |
| 16,384 | 147,456 | 66.84 / 103.65 | 5.59 / 33.42 | 66.56 / 93.96 | 1.54 / 29.88 |

[All 144 samples](timing.json) come from macOS arm64 with a local debug
compiler before the advice change, Apple Clang 21 and Node 24.15.0.
The binary and generated source digests are recorded. Each pair alternates
the first layout over three trials. Process time includes startup, input,
output and, for the interpreter, checking the source. It excludes the
native and Web builds. Small differences near the startup cost are noisy.
These are local observations of these two programs.

## Copy work

Each new piece contributes nine bytes. For *n* prepends the total previous
text copied is **9 × n × (n − 1) / 2**. The `logical_bytes` fields in the
timing file are a calculation from the source. The zero for append assumes
that the allocation always has room. Actual growth can move earlier bytes.

The [interpreter](../../../../src/interpreter/string_append.rs) can grow
the first operand. The [native emitter](../../../../src/codegen/native_emit/string_ops.rs)
can also reuse a left-hand accumulator. Their allocation and physical
memory traffic were not instrumented.

In a [separate Web Wasm run](copies.json) the [observer](web_copies.py)
inserts a counter before every `memory.copy` in a temporary module using
`wasm-tools`. Each counter adds the length and leaves the operands intact.
The companion host binds the instrumented module's digest, retaining the
usual loader check. The original package is untouched. The observer
subtracts the counts before entry and checks every output byte against the
same independent expectation. The two alphabets gave identical counts.

| Pieces | Old bytes from the prepend formula | All append copy bytes | All prepend copy bytes |
| ---: | ---: | ---: | ---: |
| 0 | 0 | 27 | 27 |
| 1,024 | 4,713,984 | 25,416 | 4,723,218 |
| 4,096 | 75,479,040 | 102,177 | 75,515,922 |
| 16,384 | 1,207,885,824 | 409,338 | 1,208,033,298 |

The totals include setup within the entry call, copies of the new pieces
and any buffer growth in Wasm. They exclude JavaScript output staging
and individual load and store instructions. The
[Wasm text runtime](../../../../src/wasm/aggregate/text_memory.txt#L369-L441)
can extend a left operand in a block with sufficient capacity. Each
prepend still copies the growing right operand. The counts measure the
bytes requested by Wasm instructions. They do not measure hardware traffic.

## Why the real application is bounded

Run `semaprax check examples/json-column --lint --prepends`. The update
in [f64_long_product](../../../../examples/json-column/src/column.spx#L193-L209)
takes digits from the end of the input in groups of up to nine and
prepends a padded nine-digit result. It deserves review, but its caller
builds the decimal midpoint of a finite binary64 value. The initial integer
is at most 2⁵⁴ − 1. The scaling loop multiplies by at most 5¹⁰⁷⁵ or 2⁹⁷⁰,
so even the larger bound has only 768 decimal digits. That makes at most
86 groups per product in this caller. The benchmark deliberately exceeds
that scale to isolate the growth pattern. It does not show a bottleneck
in JSON parsing.

## Package quality check

The [local observation](quality-copies.json) records the source, compiler and
module digests for a separate, smaller run on macOS arm64. The
[static package check](../../../../docs/PACKAGE-PUBLISH-V1.md#inspect-a-package-before-publication)
identified `bench.build` on both prepend fixtures. Neither append fixture
produced a growing-copy warning. The harness verifies that each report
describes the exact bytes it builds.

| Joins | Append copy bytes | Prepend copy bytes |
| ---: | ---: | ---: |
| 64 | 2,070 | 19,314 |
| 256 | 8,559 | 298,386 |

The counts were identical for ASCII and multibyte UTF-8. At four times the
input length, the two copy totals grew by 4.13 and 15.45 times respectively.
These are observations of the instrumented Web module. All four programs
read an argument, so the standalone Core Wasm package check independently
refused them with `SPX-W114`. The Web host supplies that argument. Only the
separate benchmark executes code.

To reproduce the two-size check with the paths below, run

```sh
python3 -B benchmarks/cross-language-v1/ailang/prepends/web_copies.py --package-quality --semaprax "$SPX" --scratch "$SCRATCH" --node "$NODE"
```

## Reproduce

From the repository root, set absolute paths to the compiler, Clang,
Node and a scratch directory. Have `wasm-tools` on `PATH`. The host programs are trusted local tools.
The two commands run separately so counting does not affect timing.

```sh
dir=benchmarks/cross-language-v1/ailang/prepends
python3 -B "$dir/measure.py" --semaprax "$SPX" --scratch "$SCRATCH" --clang "$CLANG" --node "$NODE"
python3 -B "$dir/web_copies.py" --semaprax "$SPX" --scratch "$SCRATCH" --node "$NODE"
```
