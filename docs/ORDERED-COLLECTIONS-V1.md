# Ordered parallel map and checked reduction

Use `semaprax::structured_tasks::collection` to run a batch of owned inputs
through checked SEMAPRAX functions. The first Rust host profile maps
`Vec<Vec<u8>>` to `Vec<i64>` and folds a `Vec<i64>` into an `i64`.
It runs the retained interpreter. The [example](../examples/task-collection.spx)
also calls the same functions in sequence from SEMAPRAX.

```rust
use semaprax::{hir, parse};
use semaprax::structured_tasks::collection::{Cancellation, Collection, Config};

let program = hir::resolve(&parse(source, "task-collection.spx").unwrap()).unwrap();
let callbacks = Collection::prepare(&program, "collection.map", "collection.fold").unwrap();
let config = Config { workers: 2, chunk: 1, max_steps: 100_000 };
let token = Cancellation::new();
let values = callbacks.map(config, vec![vec![0; 4], vec![0; 2]], &token).unwrap();
assert_eq!(values, [4, 2]);
assert_eq!(callbacks.fold(0, values, config.max_steps, &token).unwrap(), 42);
```

## Admission

Both functions must have explicit stable identities in the same checked
revision. The map function takes one `own Bytes` and returns an `i64`.
The reducer takes two by-value `i64` arguments and returns an `i64`.
There is no environment parameter or arbitrary closure. A borrowed input,
extra capture, handle, effect or suspension fails admission. `SPX-H010`
diagnoses an invalid callback shape. Retained-call diagnostics still apply
to the identity and reachable bodies. The adapter shares the pure-call
checks and failure handling used for [pipeline stages](TASK-SCOPES-V1.md#owned-byte-pipelines).

Accept at most 256 items, each of at most 65,536 payload bytes, with
1 through 1,000,000 interpreter steps per callback. The caller transfers
the input vector on entry. Refusal drops it without dispatch. Each successful
map consumes each element once. The retained interpreter copies the bytes
into a new evaluation and settles that evaluation before returning.

## Scheduling and failure

Choose 1 through 4 workers including the caller and 1 through 64 elements
per chunk. The caller claims work too. There are no more workers than chunks.
A refused thread start leaves remaining chunks to the caller and any workers
already started. Each active callback uses one additional joined interpreter
thread. In addition to the input and final vector, the scheduler holds one
optional scalar result per input and at most one chunk of inputs and scalar
results per worker. No payload is copied by the scheduler.

Workers claim contiguous chunks in ascending order. The vector is published
in input order only after all workers join. A failure prevents new claims.
Earlier indices still finish, so the first failing input wins regardless of
completion order. Pending owners and partial results are dropped. A panic in
a callback under unwind is reported at its index.

Cancellation is checked between items and before returning the result.
Observed cancellation takes precedence over a competing error. Running calls
drain to their normal result or interpreter limit. A cancellation request
does not interrupt a running call. No partial vector is exposed.

Reduction always evaluates `combine(accumulator, item)` from left to right,
returning the initial value unchanged for empty input. Even a single element
invokes the reducer. On failure it returns the first failing index. Changing
map parallelism cannot reassociate the fold, move an overflow, or change which
contract fails first.

## Scope and evidence

The batch API has no native or Web scheduler. The ordinary source calls
in the example and its arithmetic failure case also run under native and
Web lowering. General task borrowing, user-defined element types and
parallel tree reduction are outside this profile.

- [Language checks](../tests/language/printing_web/collection.rs) cover
  ownership, shape refusal, cancellation, limits, checked failure and order.
- [Scheduler tests](../src/structured_tasks/collection/engine.rs) cover
  simultaneous calls, worker launch refusal, races, panic and drop accounting.
- [Measurements](../benchmarks/ordered-map-v1/README.md) compare against
  sequential retained calls using the same source and input.
