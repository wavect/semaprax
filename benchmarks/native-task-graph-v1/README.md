# Native task graph measurements

The [checked scopes](../../docs/TASK-SCOPES-V1.md) below each make 31 calls.
Wide runs 16 independent countdowns followed by a balanced reduction.
Skewed gives one of those countdowns eight times as much work. Deep is
one dependent chain. Each ordinary countdown takes 200,000 steps. The
[generator](inputs.py) computes expected results independently in Python.

## Original queue measurements

These results come from the [original queue implementation](https://github.com/wavect/semaprax/commit/9efbfbbb37)
and its recorded compiler hash. Deep used the queue at that revision.

The table shows medians of three fresh processes on macOS arm64, after
one untimed launch. Each process runs one graph. The sequential arm uses
ordinary immutable bindings. The task arms use identical calls and inputs
compiled with the stated worker limit, including the calling thread.
The [raw results](macos-arm64.json) include all 36 measured runs, hashes,
compiler versions, load and flags. Times include process startup and exit.
The ready, active and thread counts come from separate instrumented runs.

| Graph | Worker limit | Wall ms | Peak RSS KiB | Max ready | Max active | Threads created |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| wide | Sequential | 15.76 | 1344 | — | — | — |
| wide | 1 | 16.52 | 1344 | 16 | 1 | 0 |
| wide | 2 | 9.35 | 1392 | 16 | 2 | 1 |
| wide | 4 | 6.09 | 1440 | 16 | 4 | 3 |
| skewed | Sequential | 19.62 | 1360 | — | — | — |
| skewed | 1 | 21.29 | 1344 | 16 | 1 | 0 |
| skewed | 2 | 12.70 | 1392 | 16 | 2 | 1 |
| skewed | 4 | 9.49 | 1456 | 16 | 4 | 3 |
| deep | Sequential | 28.02 | 1360 | — | — | — |
| deep | 1 | 28.80 | 1360 | 1 | 1 | 0 |
| deep | 2 | 28.23 | 1360 | 1 | 1 | 0 |
| deep | 4 | 28.00 | 1344 | 1 | 1 | 0 |

Four workers reduced median wall time on the wide and skewed graphs.
The deep chain had one ready node at a time and created no helper thread.
The one-worker task path was slower than ordinary sequential code on
all three graphs. Three rounds rotate the four positions incompletely.
These numbers do not establish a general speedup or a crossover point.

## Dependent calls

The updated driver checks for direct calls on deep and actual queue dispatch
on wide and skewed. For deep it builds one task binary with the first selected
worker setting. The separate probe requires zero queue samples and zero thread
starts. The earlier queue measurements above retain their original meaning.

To measure small calls, pass `--shape deep --workers 4 --iterations 1
--deep-repetitions 50000` to the command below. Both programs feed each
chain's result into the next. The Python oracle checks the final value.
The worker setting should have no effect on a direct chain.

On macOS arm64, the [matched run](direct-chain-macos-arm64.json) took
29.91 ms with the queue at [20f48be541](https://github.com/wavect/semaprax/commit/20f48be54183a6a3568dc4ca73851bd92e2eb716)
and 9.74 ms with direct calls. Ordinary bindings took 10.98 ms. Each number
is the median of three fresh processes after one warmup, including startup
and 50,000 chains of 31 calls per process. The queue ran first, using the
same task source and Clang flags as the direct arm. Every run returned
561885. The short samples and fixed order limit this comparison to this
workload on this machine.

## Repeat locally

Use a trusted compiler and Clang, with a private empty scratch directory.
The [driver](measure.py) captures the actual compiler-generated C through a
temporary Clang wrapper and recompiles the measured arms with the same
optimization flags. It rejects a wrong answer, a missing queue on a branching graph or
a dispatch on a chain. Each process is bounded by a timeout.

```sh
python3 -IB benchmarks/native-task-graph-v1/measure.py \
  --compiler "$SPX" --clang "$CLANG" --scratch "$SCRATCH"
```

The [queue test](queue_test.c) forces both failure orders, partial thread
startup, an independent branch progressing while another is blocked,
a rendezvous, and wide and deep 32-node graphs. The language harness
also instruments a copy of emitted C to prove overlap at actual checked
function entries. Run the checks sequentially.

```sh
for n in 1 2 4
do
  "$CLANG" -std=c11 -O2 -Wall -Wextra -Werror -pthread -DSPX_TASK_WORKERS="$n" \
    benchmarks/native-task-graph-v1/queue_test.c -o "$SCRATCH/queue-$n" &&
    "$SCRATCH/queue-$n" || exit 1
done
cargo test --locked --offline -p semaprax --test language --test project -- \
  scoped_task native_task_graph:: --test-threads=1
```
