# Floating-point matrix products

[The application](src/app.spx) multiplies a 2 × 3 weight matrix by one sample.
It expects 20 and 47. Run from the repository root.

```sh
semaprax run examples/matrix-product
semaprax test examples/matrix-product
```

The example returned 0 and the project passed 14 declared checks locally.
To use the [library](src/product.spx) in another unprofiled Project, add
`src/product.spx` to its sources and `std.array.view = "^0.1.0"` to
`[dependencies]`. Import `matrix.product.matmul` or `matrix.product.matvec`
and `matrix.product.product` by stable ID. This is a reusable source module.

## Input and result

Both functions take `(a, av, b, bv)`. Each vector is a borrowed `Vec<f64>`.
Each [View](../../std/array-view/README.md) describes offset, extent and
stride in elements. Both depths must be one. For an m × k left view and a
k × n right view, `matmul` produces m × n values in row order. For `matvec`,
n must be one. Transposing or repeating a row requires no data copy.

The returned `Product` owns its `values`. Read `status` before using them.
A refusal returns no cells and leaves the inputs available for another call.

| Status | Meaning |
| --- | --- |
| 0 | Success. An empty outer axis gives an empty vector. With k = 0 every output is positive zero. |
| 1 | Incompatible dimensions, invalid layout or backing storage too short. |
| 2 | More than 1,048,576 output cells or 16,777,216 multiply-add steps. |
| 3 | A product or running sum became nonfinite. The result buffer may retain its capacity. |

The library checks shape and work before allocating the output. Each dot
product starts at positive zero and visits increasing inner indices. It
rounds each binary64 multiplication before addition. Negative zero added
to the initial positive zero gives positive zero. A nonfinite subtotal
cannot become finite again, so testing the completed dot detects it. Values
outside the selected views are irrelevant. [Tests](src/tests.spx) include
a cancellation-sensitive sum, a case sensitive to multiply-add contraction,
overflow and a strided input with infinities in the skipped positions.

## Cross-target checks

Set `SPX` to an absolute compiler path and `TMPDIR` to trusted scratch.
The Python scripts need Python 3.11 or later and Clang. Verification also
needs Node.

```sh
python3 -IB examples/matrix-product/verify.py
python3 -IB examples/matrix-product/measure.py
python3 -IB examples/matrix-product/allocations.py
```

The verifier stages the project test functions in the application entry
and adds a separately computed Python reference. The interpreter, native
C11 and Node WebAssembly runs passed the suite and all six reference cells.
This exercised the generated Web module in Node. Browser execution and the
exact maximum accepted work count remain untested.

## Local native measurements

On 1 January 2027, Apple M3 Pro, macOS 26.5.1 arm64, Apple Clang 21.0.0,
SEMAPRAX 0.15.0 development compiler. One executable selects all four paths.
Each process constructs the 102,400-element input and a 320-element vector,
computes eight products and checks every output. The [scalar loop](measure.spx)
uses the same initial shape, storage and work checks, accumulation order and
finite-result check. It also calls the checked position helper at each read.
The library validates each layout once and keeps checked vector indexing.

| Layout | Scalar median | Library median | Scalar / library |
| --- | ---: | ---: | ---: |
| Contiguous | 23.640 ms | 6.567 ms | 3.60× |
| Transposed | 23.566 ms | 6.583 ms | 3.58× |

[Times](native-local.json) include process startup, initialization and checks.
There was one warmup and three measured runs per path, alternating order.
The receipts identify the compiler, binary and staged project sources after
project formatting. The comparison applies only to these SEMAPRAX paths.

A [separate build](allocations-local.json) counted direct allocator requests
in generated C using [this header](allocations.h) with `/usr/bin/clang`.
All four paths made 15 calls, requesting 842,325 to 842,329 bytes, including
the inputs, results and output formatting. The two input vectors and eight
outputs account for 842,240 bytes of payload. These are aggregate requests
over a process lifetime. They exclude allocations inside external libraries
and do not measure peak live memory.
