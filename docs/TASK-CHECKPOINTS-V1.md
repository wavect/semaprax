# Cooperative cancellation in a binary task search

A Rust host can run a bounded recursive search with checked SEMAPRAX
callbacks and stop it at a logical work limit or a caller's request.
[The callback module](../benchmarks/cpu-checkpoints-v1/callbacks.spx)
defines `leaf(seed: i64) -> i64` and `combine(left: i64, right: i64) -> i64`
with explicit identities `search.leaf` and `search.combine`. Both closures
must be pure, closed and admitted by the retained interpreter. The adapter
supplies the recursive `tasks` expression and the entry point.

```rust
use semaprax::structured_tasks::search::{Budget, Cancellation, Config, Search};

let search = Search::prepare(source).unwrap();
let config = Config {
    workers: 4, max_steps: 1_000_000,
    budget: Budget { depth: 3, points: 30, child: Some((2, 3)) },
};
let token = Cancellation::new();
let receipt = search.run(config, &token).unwrap();
let decision = receipt.decision();
assert_eq!(decision["ordinal"], 4);
assert_eq!(decision["phase"], "join");
let replay_source = search.replay(&receipt).unwrap();
```

## Points and inheritance

The root seed is 1. Its descendants take seeds twice the parent seed
and twice the parent seed plus one, respectively. Depth ranges from 0
through 7. A node has an entry point before dispatch and a join point
after its leaf or children, immediately before combining any child values.
The generated source checks these points explicitly. A complete depth-3
tree visits 30 points.

Number the points from zero by visiting the entry, the left subtree, the
right subtree and the join. A global budget of N admits exactly the prefix
with ordinals below N. An optional child limit supplies a seed and a count
from that subtree's entry. It can only tighten the parent. Completing a
subtree exactly at its limit leaves other work eligible. A tie selects the
parent. Expiry stops the entire operation. The example grants three points
to seed 2, starting at ordinal 1. It stops at seed 8's join, ordinal 4.

No child receives cancellation authority, a clock or a budget setter. The
host may cancel through a clone of the token. Use a fresh token per search.
Only the host can share a token across operations. A deadline needs a host
timer that signals that token. No time source is consulted by the search.

## Running and stopping

One to four workers including the caller split their budgets across right
and left subtrees. A refused start leaves the subtree to its parent. At each
point the worker checks the earliest known stop and then the external token.
Work waiting to enter a subtree can stop without entering a callback.
A callback that passed its point runs to completion or its interpreter limit
of 1 to 1,000,000 steps. No callback is preempted. A request after the last
point may have no effect.

A failed leaf belongs to its entry ordinal and a failed combine to its join
ordinal. The lowest ordinal wins even when a later callback finishes first.
A later cancellation cannot replace that failure. Every started call drains.
The checked interpreter settles local owners on each call. Only scalars cross
the split, so there is no shared user finalizer to retry. Caller-visible
results and decisions are published after every helper has joined.

## Replay

The typed receipt binds exact source bytes, callback limits, worker budget,
subtree limits and the selected outcome. `decision()` exposes a
`semaprax.task-checkpoint.v1` schedule decision. A replay first rejects source
drift, then executes the callbacks on one worker, forcing any observed
external stop at its recorded ordinal. On agreement it emits portable
SEMAPRAX source with that logical cutoff. A complete projection returns
the computed i64. A cancelled projection returns `-1 - ordinal`. Read the
decision to distinguish a negative successful value. A checked language
failure still fails. Interpreter resource or host failures cannot be
reproduced as portable program values.

The [schedule tool](../scripts/task_schedule/README.md#cpu-checkpoint-replay)
checks the record against supplied source. The record grants no authority.
Matching replay cannot authenticate a claimed external event or recover
OS timing. [Measurements](../benchmarks/cpu-checkpoints-v1/README.md)
separate dispatcher cost from checked callback behavior.

This profile provides live cancellation to the Rust-hosted search.
Interpreter, native and Web run the deterministic source projection.
The native two-argument split pool has its own admission rules. An arbitrary
compiled loop or ordinary task scope gains no implicit cancellation checks.
