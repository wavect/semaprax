# Skip-ahead costs on two deterministic streams

The [standard operations](../../docs/STANDARD-LIBRARY-V1.md#skipping-steps)
compute the last value without visiting every state. This changes the
algorithm. Use the [separate Bend comparison](../../docs/BEND2-REVIEW.md#portable-low-word-arithmetic-30-december-2026)
for a loop that visits each state in both languages.

| Workload | Linear median | Skip-ahead median | Output |
| --- | ---: | ---: | ---: |
| 12,000,000 low-word steps from 1, multiplier 31, term descending from 11,999,999 | 13.878 ms | 1.843 ms | 1953391233 |
| 64 consecutive jumps of 100,000 Park–Miller steps from seed 1 | 30.755 ms | 1.893 ms | 753698938 |

The [driver](advance.py) checked every output against independent Python
arithmetic. It iterated the low-word recurrence directly and used modular
`pow` for the random stream. The [36 process measurements](evidence/advance-v1.json)
include one warmup per arm (block −1) followed by two balanced four-block
cycles. Medians exclude warmups. Each sample includes process startup and
output. Fixed inputs allow compiler simplification. These measurements do
not estimate throughput on arbitrary inputs or the cost of generating all
intermediate values.

The run used the same cached SEMAPRAX compiler, Apple clang 21 at -O2 and
arm64 Darwin 25.5.0 host as the [word comparison](evidence/word-comparison-v1.json).
It checked the source, C and binary hashes of that run's plain word control
and reused its executable. Three fresh builds used the prior and current
random modules with an identical caller and the two exact standard word
declarations with a direct call. No rebuilt bundled dependency was needed.

For replay, retain the original word comparison scratch directory as
`WORD_SCRATCH`. Its binaries are local and platform specific. Use an empty
directory for `EMPTY_SCRATCH` and trusted local tools in an offline sandbox.

```sh
git show f6004089c4829c310c42ec0556992f4d248b8cd5:std/random/src/random.spx > "$TMPDIR/random-before.spx"
python3 -IB benchmarks/bend2-law-v1/advance.py --semaprax "$SPX" \
  --scratch "$EMPTY_SCRATCH" --prior "$WORD_SCRATCH" \
  --previous "$TMPDIR/random-before.spx"
```
