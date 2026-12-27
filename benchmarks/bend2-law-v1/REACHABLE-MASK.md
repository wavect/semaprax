# Checked loop guards and a low-word mask (#3376, #3382, #3383)

The two new [plain](fixtures/reachable-pair-v1/plain-mask.spx) and
[pair](fixtures/reachable-pair-v1/pair-mask.spx) fixtures change exactly one
expression in each SEMAPRAX input to the [original comparison](../../docs/BEND2-REVIEW.md#reachable-untaken-parallel-branch-27-december-2026).
They replace `% 4294967296` with `& 4294967295` and preserve the stable IDs.
The mask is an explicit source edit. For each of the four SEMAPRAX
sources, a separate build changes only how generated C communicates
failure to the optimizer.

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

## The compiler change

For ordinary native loops with public failure handling, two inline
wrappers forward to the existing cold arithmetic and call-depth failure
recorders. Each checks that the returned token is nonzero. A zero token
from either failure path would violate a runtime invariant. This gives
clang a reason to keep the successful iteration's private depth in a
register. The generated source still checks depth and arithmetic, keeps
the selected failure and restores depth before returning. A status test
reuses one context at depth 254 across overflow, depth denial and recovery.

The guard experiment regenerates four C files independently from the
corresponding authenticated translation units and uses their recorded
clang flags. The [emitter regression](../../tests/native/status_abi.rs)
compares all four complete generated C files by byte length and SHA-256
against the timed inputs. The archived SEMAPRAX executable itself still
emits the earlier templates. The production comparison depends on that
regression passing.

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

All ten native programs run in fresh processes with the same working
directory and environment, including `BENDRTS="--threads 2"`. Each runs
once for warmup, then once in each of ten measured blocks. Every arm
occupies each position once and every directed adjacency occurs once
within blocks. Every run must exit successfully with empty stderr and
exactly `1953391233` followed by a newline, independently recomputed
by the original Python oracle. The report retains individual observations
and hashes and computes fresh medians excluding warmups. Durations include
startup, output and exit. Short runs include scheduling noise and make no
claim about active parallel dispatch. Compare each mask against its own
remainder baseline and the corresponding Bend arm, including any losses.

## Results on the same arm64 Mac

The [receipt](evidence/reachable-cross-v1.json) retains all 110 processes.
Each printed the expected word. The old compiler is d6db67f76. The Bend
builds use 6dda2093a. The same Apple clang 21.0.0 compiled the SEMAPRAX
inputs with -O2 and the Bend inputs with -O3, pthread and libm.

| Program | Source bytes | cl100k_base | o200k_base | Binary bytes | Median ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| Bend plain | 543 | 212 | 211 | 71,288 | 10.992 |
| Original plain | 581 | 205 | 205 | 34,280 | 23.737 |
| Mask plain | 581 | 205 | 205 | 34,280 | 23.601 |
| Guards plain | 581 | 205 | 205 | 34,216 | 19.657 |
| Both plain | 581 | 205 | 205 | 34,216 | 13.715 |
| Bend pair | 535 | 210 | 209 | 71,704 | 48.706 |
| Original pair | 625 | 213 | 213 | 34,280 | 23.733 |
| Mask pair | 625 | 213 | 213 | 34,280 | 23.679 |
| Guards pair | 625 | 213 | 213 | 34,216 | 19.636 |
| Both pair | 625 | 213 | 213 | 34,216 | 13.697 |

The mask alone moved both medians by less than 1%, too little to
distinguish from noise here. With the guards the mask saved another
5.94 ms on each input. The combined plain loop still took about 25%
longer than Bend. The combined pair took about 72% less time. Bend's
pair also cost three to four fewer source tokens. The edit changes no
token counts for either SEMAPRAX program. We counted complete files
individually, excluding any agent transcript or tool calls.

Recount with tiktoken 0.12.0 and both vocabularies cached locally.
The reader checks the original receipt, inputs, order, outcomes and
medians without executing the measured programs.

```sh
python3 -IB benchmarks/bend2-law-v1/reachable_recount.py
```

## Separating the scalar template from the loop change (#3389)

The [9765a6422 retry](https://github.com/wavect/semaprax/actions/runs/52140883571/job/161229327066)
matched all four timed C files. The independent non-loop check in
[`src/codegen/tests.rs`](../../src/codegen/tests.rs) failed. It builds
`increment(41)` and hashes the entire translation unit. Capturing the
input to clang with the earlier d6db67f76 compiler also gave 31,067 bytes
and SHA-256 `c7f4b545d8cc0f735a7e4012c2ca7b1df4e65c8a9df9b4cd4ff9c398d1012b2b`.
That capture stopped before clang ran.

The difference is confined to the two scalar runtime fragments.

- [b42318e88](https://github.com/wavect/semaprax/commit/b42318e88)
  adds `cold, noinline` to the arithmetic and depth failure recorders.
- [faa990d09](https://github.com/wavect/semaprax/commit/faa990d09)
  supplies a table of operation descriptions and looks them up after
  the early arithmetic and depth returns.

Substituting the complete `core.c` and `public_failure.c` fragments from
5eba7b3af in the captured unit gives 27,331 bytes and SHA-256
`f78fea3bb811be251870ea0d7ef36a7eb838b0d47196e30d32eb52b0cde285d1`,
the original assertion. That substitution attributes the difference.
The production check still requires the emitter itself to match.

The [plain selector](../../src/codegen/native_scalar_runtime/plain.rs)
uses validated HIR. It accepts a limited straight-line subset of ordinary
unmetered legacy C. Calls can only target the immediately preceding
declaration. Checked arithmetic and depth are the only reachable failures
and both return before the operation table. Those checks, recorders,
messages and exit codes remain in the emitted program. A conversion,
contract, recursive call or other unrecognized expression keeps the
general runtime. No digest or source name participates in selection.
