# Local batched native work

The [local observations](local.json) compare native processes at several
work sizes. Every process computes a rolling checksum over a deterministic
sequence. Timings include launch, loading, checking, output and waiting.
Use the no-work rows to see how much startup can matter.

## What runs

- GCD compares SEMAPRAX remainder with the pinned Kōdo quotient and
  multiply/subtract form. The arithmetic operations differ.
- Iterative Fibonacci compares two loops with the same input bounds. The
  Kōdo loop is hand-written for this experiment. A separate pair keeps
  upstream recursion and the same SEMAPRAX loop. Inputs range from 0 to 20.
- Square root compares two SEMAPRAX implementations. Both retain their
  checked contracts. See the [separate boundary cases](../scalar_alternatives/README.md)
  for independent checks of floor behavior.

For each iteration the program folds the result into
`(acc * 17 + value) % 1000003`. All intermediates fit signed i64 at the fixed
scales. Python calculates the expected result independently. Counts are 0,
250, 2,500 and 250,000. The recursive pair stops at 2,500. Each of 30
binaries has one warm run and 30 recorded observations. Pair order reverses
each round. Every run must exit successfully with empty stderr and the exact
expected line of stdout. A separate changed program for each language returns
the GCD plus one. Its 250-iteration checksum must match the changed oracle
and differ from the original.

## Interpreting the evidence

Each row records the argument vector using `compiler` for the supplied
SEMAPRAX executable and `kodoc` for Kōdo. Both use the tools' default
code generation settings for the requested native builds. No release
flag or contract bypass is requested. See the [local tool setup](../NATIVE.md).
The runner uses a monotonic clock around spawn and blocking wait on a
POSIX host with `SIGALRM`. A polling wait can round short runs up to the
next polling interval. The timer excludes file validation, compilation
and disassembly. All builds and trials are sequential in a private scratch
directory with per-command deadlines and a 165-second overall trial budget.

The receipt checks every sample against the ordered events, command,
source and binary identities, exit and independent output. These are local
consistency checks. Hashes cannot establish the provenance of a build.
For each largest binary the runner records the listing size and the hash
of up to the first 128 KiB of `otool` or `objdump` output. It includes a
bounded selection of call, divide and multiply instructions in that prefix.
Truncation, inlining, constant folding and unrelated code limit interpretation.
Neither this inspection nor the negative controls prove that all loop work
survived optimization. No portable ranking follows from these observations.

Use trusted absolute executable paths and an existing private SSD scratch
directory. The two compilers and the Kōdo runtime are local, and the checkout
must contain the pinned Kōdo objects. The Kōdo binary may require the local
`libz3.dylib` on macOS.

```sh
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/kodo/batched_native -p 'test_bench.py'
python3 -I -B benchmarks/cross-language-v1/kodo/batched_native/bench.py --compiler "$SPX" --kodo "$KODO" --kodoc "$KODOC" --runtime "$KODO_RUNTIME" --z3-library "$Z3_DYLIB" --scratch "$SSD_SCRATCH" > "$SSD_SCRATCH/local.json"
```

## Carrying the quotient

[This follow-up](quotient.spx) reuses the condition's quotient in the
Newton update. The [separate run](local-quotient.json) includes a no-work
control and the 250,000-input workload. All six possible orders of the
three variants occur five times apiece after warmup. The boundary runner
uses a local Node executable with Core Wasm support. Both token vocabularies
must be available locally to tiktoken 0.12.0. Use a private `TMPDIR` on the
same volume.

```sh
python3 -I -B benchmarks/cross-language-v1/kodo/batched_native/quotient.py \
  --compiler "$SPX" --node "$NODE" --scratch "$SSD_SCRATCH" > "$SSD_SCRATCH/quotient.json"
```

## Complete native listings

`complete_listings.py` rebuilds all eight arms using the original materializers.
It runs gcd, iterative Fibonacci and square root at 250,000 iterations and
recursive Fibonacci at 2,500. Each output must match an independent checksum
before the local `otool` or `objdump` runs. The scanner hashes each complete
listing in 32 KiB chunks, counts instruction mnemonics separately from literal
words and rejects output beyond 256 MiB. Builds and scans run serially.

In the [local replay](local-complete.json), all three Kōdo listings exceeded
96 MB. Each had 2,179,057 parsed instructions and 15 literal words. The five
SEMAPRAX listings ranged from 60 to 829 instructions. These whole-binary
counts include runtime code and cannot establish hot-path cost, executed
instruction count or whether the optimizer elided work. The separate receipt
binds sources, binaries, tools, materializer, output, listing and upstream inputs.

```sh
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/kodo/batched_native -p 'test_complete_listings.py'
python3 -I -B benchmarks/cross-language-v1/kodo/batched_native/complete_listings.py --compiler "$SPX" --kodo "$KODO" --kodoc "$KODOC" --runtime "$KODO_RUNTIME" --z3-library "$Z3_DYLIB" --scratch "$SSD_SCRATCH" > "$SSD_SCRATCH/complete-listings.json"
```
