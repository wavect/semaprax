# Low-word mask in the reachable pair comparison (#3382)

The two new [plain](fixtures/reachable-pair-v1/plain-mask.spx) and
[pair](fixtures/reachable-pair-v1/pair-mask.spx) fixtures change exactly one
expression in each SEMAPRAX input to the [original comparison](../../docs/BEND2-REVIEW.md#reachable-untaken-parallel-branch-27-december-2026).
They replace `% 4294967296` with `& 4294967295` and preserve the stable IDs.
This measures an explicit source edit under one compiler.

## Why this edit works here

Let M = 2³². Initially acc = 1. Assume 0 ≤ acc < M at the top of a
nonempty iteration. The positive countdown is at most 12,000,000.
Decrementing it gives 0 ≤ n ≤ 11,999,999. The false branch computes

- 0 ≤ 31 × acc ≤ 133,143,986,145
- 0 ≤ v = 31 × acc + n ≤ 133,155,986,144 < 2³⁷

Both operations therefore fit signed i64. Write v = qM + r with
0 ≤ r < M. For nonnegative v, signed remainder gives r, and the low
32 bits selected by the mask also give r. This restores the invariant
for the next step. Bend's U32 multiply and addition reduce modulo M at
each operation, yielding the same r because taking away multiples of M
before adding n preserves the residue. All four source shapes start with
the same accumulator and always pass false, so induction gives the same
final word. This argument depends on the admitted inputs. For v = −1,
signed remainder by M gives −1 while the mask gives 4,294,967,295.

## Local replay

Use the trusted, retained directory from the [four-arm receipt](evidence/reachable-pair-v1.json),
its exact SEMAPRAX executable, the same host and clang on PATH. Supply
a separate empty directory on the external volume and run offline.

```sh
python3 -IB benchmarks/bend2-law-v1/reachable_mask.py \
  --prior "$PRIOR" --scratch "$SCRATCH" --semaprax "$SPX" > "$REPORT"
```

The driver pins the archived JSON and checks each original source,
translation unit and executable against it before reuse. It checks both
local tools and the clang version and target. The two new builds use
the original input basenames in scratch, with only the executable names
changed in the build commands. The wrapper captures `arm4.c`, `arm5.c`
and their flags before forwarding to clang. The driver requires identical
flags after normalizing temporary paths. Original Bend build metadata
comes from the receipt. Replay invokes neither Bun nor a Bend compiler.

All six native programs run in fresh processes with the same working
directory and environment, including `BENDRTS="--threads 2"`. Each runs
once for warmup, then once in each of six measured blocks. Every arm
occupies each position once and every directed adjacency occurs once
within blocks. Every run must exit successfully with empty stderr and
exactly `1953391233` followed by a newline, independently recomputed
by the original Python oracle. The report retains individual observations
and hashes and computes fresh medians excluding warmups. Durations include
startup, output and exit. Short runs include scheduling noise and make no
claim about active parallel dispatch. Compare each mask against its own
remainder baseline and the corresponding Bend arm, including any losses.
