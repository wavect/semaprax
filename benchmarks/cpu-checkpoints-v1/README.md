# CPU checkpoint costs and decisions

The [driver](bench.rs) first runs the [SEMAPRAX callbacks](callbacks.spx)
on the Rust-hosted retained interpreter with four workers and checks each
receipt again on one worker. The complete search returns 464. The parent
budget stops at the root join (29). The [child budget](child.json) stops
at the first leaf join (4).

[Raw observations](results.txt) include two separate dispatcher probes
using optimized Rust callbacks, on an Apple M3 Pro with rustc 1.98.0.
These isolate checkpoint overhead from interpreter startup. The first
three lines contain the checked program decisions.

- Each `cost` line gives nanoseconds per depth-7 tree for direct recursion
  and for the one-worker dispatcher with no cancellation. Each value averages
  50 searches. Order alternates across 11 pairs. The two medians were
  58,014 ns and 59,501 ns, a 2.56% difference including scheduler setup,
  failure handling and 510 checkpoint checks. This short run does not
  establish a general slowdown.
- Each `drain` line gives nanoseconds from signalling through mandatory
  join, remaining arithmetic iterations and total entered leaves. The
  rendezvous holds one leaf until its sibling cancels. The already started
  leaf then completes exactly 100,000 iterations. No further leaf or
  combine starts. All 11 runs selected the same join at point 4. Median
  time to drain was 410,583 ns, range 408,083 to 432,167 ns.
  The work amount is injected. It is not a bound for other callbacks.

Build against the compiler library from the same checkout and focused
language-test build. The benchmark includes the dispatcher source by path.

```sh
rustc --edition=2021 -O benchmarks/cpu-checkpoints-v1/bench.rs \
    -L "dependency=$deps" --extern "semaprax=$lib" -o "$scratch/bench"
"$scratch/bench"
```

See [the replay command](../../scripts/task_schedule/README.md#cpu-checkpoint-replay)
and [the execution contract](../../docs/TASK-CHECKPOINTS-V1.md).
