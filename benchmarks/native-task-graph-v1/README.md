# Native task graph measurements

The [checked scopes](../../docs/TASK-SCOPES-V1.md) below each make 31 calls.
Wide runs 16 independent countdowns followed by a balanced reduction.
Skewed gives one of those countdowns eight times as much work. Deep is
one dependent chain. Each ordinary countdown takes 200,000 steps. The
[generator](inputs.py) computes expected results independently in Python.

## Local results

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

## Repeat locally

Use a trusted compiler and Clang, with a private empty scratch directory.
The [driver](measure.py) captures the actual compiler-generated C through a
temporary Clang wrapper and recompiles the measured arms with the same
optimization flags. It rejects a wrong answer or a task run without
queue observations. Each process is bounded by a timeout.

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
