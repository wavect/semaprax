# Transform two halves of one Rust buffer

[callbacks.spx](callbacks.spx) uppercases lowercase ASCII letters at even
offsets and adds the absolute offset modulo 256 to a byte. The Rust
[driver](bench.rs) assigns the first operation to bytes 0 through 2047
and the second to bytes 2048 through 4095. Each callback receives only
the offset and byte. See the [host contract](../../docs/STRUCTURED-TASKS-RUNTIME-V1.md#transforming-disjoint-byte-ranges-from-rust)
for admission, ownership and failure behavior.

## Local result

On an Apple M3 Pro running macOS 26.5.1 with rustc 1.98.0, the median for
4,096 checked interpreter calls was **638.985 ms with one worker** and
**341.539 ms with two workers** (1.87×). These [five paired samples](results.csv)
use the changes for #4219 on base `498ab9a36a`. The library used the
unoptimized Cargo test profile and the driver was optimized. This measures
one local workload. Release performance and native and Wasm parallel
execution were outside this measurement.

Both routes process the same input and use the same prepared plan. The
driver warms each route once, alternates which runs first and measures
`apply` through the final join. It constructs the input outside the timer.
After every run it checks every byte against an independent Rust calculation
and compares the vector address and capacity to their values before the call.

## Reproduce

Use the library built by the focused language test in this checkout.
Set `lib` to that exact rlib, `deps` to its dependency directory and
`scratch` to a private temporary directory.

```sh
rustc --edition=2021 -O benchmarks/byte-transforms-v1/bench.rs \
    -L "dependency=$deps" --extern "semaprax=$lib" -o "$scratch/bench"
"$scratch/bench"
```
