# Mapping a short prefix

On an Apple M3 Pro running macOS, mapping only the first 32 elements
took about half the time of mapping the entire vector and then taking 32.
The measured difference between the prefix helper and a hand-written
loop is too small to rank them from three samples.

| Native SEMAPRAX implementation | Median warm time per call | Peak RSS (bytes) |
| --- | ---: | ---: |
| `map` then `take` | 407.38 µs | 3,604,480 |
| Explicit loop | 204.93 µs | 1,982,464 |
| `take_map` | 200.71 µs | 1,966,080 |

Each process generated seven vectors of consecutive integers starting
at zero, with lengths 65,536 through 65,542. All seven sums had to equal
528 after incrementing and summing the first 32 elements. Each timing
includes constructing the input and writing the result. The eager version
also evaluates the remaining callbacks. That distinction matters for a
callback that can fail beyond the prefix.

After one warmup process per implementation, three rounds rotated their
order. Each warm time is the elapsed time between observing the first
and seventh results divided by six. All nine windows were usable.
The table reports the median time and maximum process RSS for each
implementation. Scheduling, pipe delivery and allocation costs can vary.
These are local measurements of three SEMAPRAX programs. They do not
measure AILANG or establish a portable speedup.

Run from the repository root with a matching CLI and a fresh output directory.

```sh
python3 -IB benchmarks/cross-language-v1/ailang/warm/prefix.py \
  --compiler /path/to/semaprax --out /path/to/new-directory
```

[Raw observations and input digests](prefix-macos.json) · [Benchmark](prefix.py)
