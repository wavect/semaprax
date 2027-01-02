# Ordered byte map and reduction

The [checked program](input.spx) computes a rolling checksum over each
128-byte payload. The [driver](bench.rs) independently computes each checksum
and their sum in Rust. It checks every mapped value in order and the exact
left fold after **each** sample. The reference invokes the prepared retained
callbacks sequentially. The [collection API](../../docs/ORDERED-COLLECTIONS-V1.md)
uses the same callbacks and a chunk size of one. Each route uses one joined
interpreter thread per call, including each step of the serial fold.

## Results on Apple M3 Pro

Local arm64 macOS 26.5.1, rustc 1.98.0. The driver was optimized and the
interpreter library used the unoptimized Cargo test profile. The
[raw samples](results.json) are from this change on base `efd099cb10`.
Each cell is one fresh process with five timed batches. Route order rotates.
Medians below exclude preparation, input construction, validation of answers
and the fold. The process RSS includes all those steps.

| Items | Sequential ms | 1 worker ms | 2 workers ms | 4 workers ms |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 0.857 | 0.713 | 0.645 | 0.602 |
| 2 | 1.156 | 1.176 | 0.670 | 0.669 |
| 8 | 4.625 | 4.613 | 2.567 | 1.578 |
| 32 | 18.469 | 18.543 | 10.549 | 5.792 |

At 32 items the four-worker map reached 5,525 items/s versus 1,733
sequentially (3.19×). Median combined map and fold time fell from 19.90
to 7.29 ms. Peak process RSS for this row was 30.30, 30.16, 30.47 and
31.11 MiB respectively. Two items was the first batch large enough for
overlap and showed a gain here. A singleton uses one worker in every
configuration. Its spread illustrates noise in these short runs. At two
items even the four-worker configuration starts only two workers. These
observations do not establish a general crossover or release throughput.

## Reproduction on macOS

Use the library from the focused language test build of this checkout.
Supply the exact matching rlib and its dependency directory. Keep the driver
and temporary files on the same external volume.

```sh
rustc --edition=2021 -O benchmarks/ordered-map-v1/bench.rs \
    -L "dependency=$deps" --extern "semaprax=$lib" -o "$scratch/bench"
python3 -B benchmarks/ordered-map-v1/measure.py "$scratch/bench"
```
