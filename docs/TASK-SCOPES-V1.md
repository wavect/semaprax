# Checked task scopes v1

A task scope names the results of several calls and selects one of them
as the value of the scope. Passing a result as an argument declares a
dependency. The example returns 66.

```semaprax
module app.main;

@id("seed") fn seed(x: i64) -> i64 { x + 1 }
@id("left") fn left(x: i64) -> i64 { x * 2 }
@id("right") fn right(x: i64) -> i64 { x + 3 }
@id("combine") fn combine(x: i64, y: i64) -> i64 { x * 10 + y }
@id("unrelated") fn unrelated() -> i64 { 7 }
@id("main") fn main() -> i64 {
    let x = 2;
    tasks {
        let root = seed(x);
        let a = left(root);
        let extra = unrelated();
        let b = right(root);
        let outcome = combine(a, b);
        join outcome
    }
}
```

## Source and verification

A scope is an expression with 1 to 32 immutable, unannotated bindings
and one final `join name`. Each initializer is a direct, monomorphic
call with 0 to 8 arguments. An argument is a scalar literal, a variable
in scope, an earlier task result or an owned record or byte field as described
[below](#whole-byte-owners-and-immutable-views). Bind negative values, nested calls
and other computations before the scope. For scalar scopes, multiple reads of one result
are allowed. A result becomes available only after its call succeeds.
The joined name must belong to this scope. No task handle is exposed.

The verifier uses the resolved function signature, including imports
from a locked package. Scalar calls must be pure and take and return by-value
Copy scalars. Ordinary type, contract, ownership and effect checks still
apply. Functions with a suspension or session clause are excluded.
The contextual expression leaves calls to functions named `tasks`,
`join` and `parallel` unchanged. Parenthesize a task scope when a
condition could be mistaken for a block delimiter.

| Diagnostic | Cause |
| --- | --- |
| `SPX-P199` | Invalid task declaration or join, duplicate name, cycle, forward reference or exceeded task or argument limit |
| `SPX-T202` | Unknown input or use of a task name outside its scope |
| `SPX-T209` | Shadowing an enclosing binding |
| `SPX-T398` | Inadmissible task target or signature |
| `SPX-T399` | A repeated move or a view whose independence from a moved owner cannot be established |
| `SPX-H006` | Inconsistent task markers, dependencies or targets in supplied HIR |

## Execution

The reference schedule visits declarations in source order. It reads
arguments left to right and completes each checked call before the next
one. All declarations on a successful path execute once, including
`extra` above. A task in an untaken branch never runs. The first failing
call selects the failure, even if a later call could also fail. All
started calls have settled at that point. No partial result is published.
Ordinary call-depth, arithmetic and execution limits remain in force.

The interpreter and Web implementations use checked blocks and calls for
this schedule. Native code can overlap eligible calls as described below.
The [native pair](SCOPED-PAIR-V1.md) and the [scripted model](SCOPED-TASKS-V1.md)
have their own execution rules.

## Independent HTTP calls

[HTTP task scopes](TASK-HTTP-V1.md) contain only zero-argument Boolean
functions declaring `network.http` and optionally its recorded mode.
The Rust host may explicitly authorize overlapping GETs with a shared
deadline, per-child grants and bounded reservations.

## Browser workers

The [opt-in Project generator](../scripts/web_tasks/README.md) dispatches
a closed graph of exported i64 calls across isolated Wasm workers.
The embedding page grants queue, worker, module and message bounds.
See the [local Chromium results](../scripts/web_tasks/chromium.json) for
overlap, input handling and cancellation (#4147).

## Native scheduling

On Unix and macOS, the native emitter can run bounded scalar computations
and [immutable byte readers](#whole-byte-owners-and-immutable-views)
concurrently in an ordinary function body. Each invocation gets its own
typed inputs, result fields, dependency masks, worker contexts and error
slots. The caller snapshots scalars and view descriptors left to right.
These reads are infallible. A task may read a sibling result only after
that sibling succeeds. The scope publishes its joined result only after
all workers finish.

The ready set represents all 32 positions without a separate overflow
queue. A worker claims the earliest ready declaration, runs its checked
function outside the queue lock and publishes completion under the lock.
For a singleton or a chain where every later task reads the immediately
preceding result, the native emitter uses ordinary checked calls in the
caller. Such a chain cannot have two ready tasks. The emitted code skips
the task frame, dispatch and queue, even when a row reads a result twice.
The semantic graph still records all dependencies and their positions.
A row that can run independently breaks this chain. See the [focused
comparison](../benchmarks/native-task-graph-v1/README.md#dependent-calls).

Independent work can start additional
threads, up to four workers including the caller by default. Compile the
emitted C with `-DSPX_TASK_WORKERS=N` for a limit of 1 through 16. A
failed thread start leaves unclaimed work for existing workers. A failed
queue initialization uses source order. No call is retried.

A failure cancels unclaimed work at or beyond its source position.
Earlier declarations still run. An already running independent sibling
may finish, but no dependent of the failed task starts. The earliest
failing declaration wins even if a later one failed first. Each started
call runs once. The parent joins all helpers, copies the selected failure
and its diagnostic details into the parent arena and discards the child
contexts. Cancellation is cooperative at task boundaries. The runtime
does not interrupt a running call.

The emitter rechecks the entire callee graph, including contracts.
It admits scalar expressions, immutable locals, conditionals, direct
calls to other eligible helpers and the [bounded countdown fold](SCOPED-PAIR-V1.md#bounded-countdown-folds).
The ready queue refuses cycles and nested worker scopes. It checks at most 65,536
expressions per scope, caps the sum of calls and loop iterations per
task at 67,108,864, and limits a call path to 4,096 expression and
frame units (16 units per frame). These are admission limits, not
measurements of stack bytes or elapsed time.

A graph outside those bounds keeps ordinary checked execution. Other
serial cases include metered programs, active runtime tracing, contexts
over 16 KiB, cleanup routes requiring a separate exit selection and
non-POSIX builds. A worker
inherits invocation identity and call depth. It receives no imports,
capabilities, provider state or trace buffer. The queue is local to one
graph. Mixed programs do not retain an idle pair worker across graphs.

See [native measurements and queue checks](../benchmarks/native-task-graph-v1/README.md).

For one provider-free scope, [record and replay native queue decisions](../scripts/task_schedule/README.md)
or explore failure and deadline races in a bounded model (#4149).

## Native recursive splits

One recursive shape can instead use a bounded pool (#4145). For example,
the [checked tree fixture](../tests/language/printing_web/native_task_graph.rs)
has an i64 depth and seed, requires `depth >= 0 && depth <= 12` and
declares `decreases depth`. The zero-depth branch computes a leaf. In
the other branch the following scope splits the input.

```spx
let smaller = depth - 1;
let left_seed = seed * 2;
let right_seed = left_seed + 1;
tasks {
    let a = tree(smaller, left_seed);
    let b = tree(smaller, right_seed);
    let r = combine(a, b);
    join r
}
```

The two direct self calls must both take the same checked decrement
and independent seed arguments. Only the third task may read those
results. It calls a different helper and supplies the joined value.
The emitter rechecks the enclosing body, contracts and reachable callees,
including both branches. A stricter upper bound is fine. At most 8,191
nodes can run, with at most 16,777,216 calls and countdown steps charged
per node, excluding its two subtrees. The call path charge includes
all recursive levels. Other recursion and nested task shapes stay serial.

On supported POSIX builds each invocation above the cutoff owns a pool.
`SPX_TASK_WORKERS` includes the caller. `SPX_SPLIT_FRONTIER` limits
outstanding right subtrees to 1 through 16 (default 16).
`SPX_SPLIT_CUTOFF` sets the remaining depth at which an entire subtree
runs inline (0 through 12, default 2). A worker requests a 1 MiB stack
by default. A failed pool setup runs inline. Failed thread creation
disables new starts and leaves existing workers available.

Assigning a right subtree to a reserved thread commits that call to run.
The caller computes the left side, then waits for that assignment to settle.
Without a free thread or frontier slot it does both in source order and
descendants can ask again. No unassigned child blocks a parent. An assigned
right call may run even after a left failure. It can skip later nested
splits above the cutoff once it sees the failure. Started work drains,
and the caller selects left failure before right failure before combine.
No external cancellation, timer or I/O authority is introduced.
See the [measurements and forced interleavings](../benchmarks/native-split-v1/README.md).

## Whole byte owners and immutable views

In a pure scalar-result scope a task may instead call a monomorphic
`fn(view: borrow Slice<u8>) -> i64` or `fn(input: own Bytes) -> i64`.
Pass one whole outer binding or move a `Bytes` field out of an owned byte
record. A call may borrow the same immutable view
as another task, including overlapping ranges. A move consumes its owner
once at the ordinary checked call boundary. By-value scalar tasks may
use the resulting integers.

Each such call may take up to seven additional by-value scalar arguments.
The capture can appear in any position. For example, a reader can use an
offset from an earlier task and pass its result to a consumer of a separate
buffer.

```spx
tasks {
    let offset = add(base, 1);
    let value = read(offset, 1, view);
    let total = consume(value, 1, body);
    join total
}
```

A scalar input can be a literal, a whole scalar binding or a previous
result. A computed input needs a separate binding. The same rule applies
when moving a [byte record](#moving-records-into-tasks). A read-only
task can instead [compare several views](#reading-multiple-byte-windows).
A consuming task can [take several separate owners](#moving-several-owners-into-one-task).
Ordinary call evaluation and ownership commit still run left to right. Only the [bounded native fold](#seed-a-native-byte-fold)
can dispatch a parameterized reader. Ownership transfers stay on the caller.

The [task facts](#inspection) give the capture's zero-based argument
position. An owner's commit names this same parameter. Each dependency
records its own argument position independently.
[Graph v92](NESTED-OWNED-BYTE-RECORDS-V1.md#graph-v92-and-scalar-arguments)
covers mixed projected loans and transfers with scalar arguments.

A [locked dependency](../tests/project/scoped_tasks.rs) can provide the
reader and the consumer. Use an ordinary Project without a `profile`.
The [joined program](PROJECT-PROGRAM-V1.md#dependencies) checks the imported
bodies with the caller. The scalar snapshot alone rejects an `own Bytes`
import. Export the application entry for the Web page so that the generated
runtime handles the buffers. The caller still gets `SPX-T399` for conflicting
tasks and `SPX-O101` for a second use of the transferred owner after join.

A nongeneric caller can read a header and transfer a different buffer
in one scope. Here `header` and `body` are separate owned `Bytes` bindings.

```spx
let view = bytes_as_slice(header);
tasks {
    let a = sum(view);
    let b = size(body);
    let c = add(a, b);
    join c
}
```

A reader can also borrow one owned `Bytes` field while a different
task consumes a sibling. For example, a view bound with
`let view = bytes_as_slice(packet.right.payload);` can accompany
`consume(packet.left.payload)`. A range of that view still borrows
the entire right payload. It cannot accompany a move of the right payload.

In a mixed scope each reader must trace to an owned buffer or a byte
leaf of an admitted owned record. An alias or range preserves the root
and every field in the path. On a shared root, equal paths and paths
where either is a prefix of the other conflict. The verifier compares
captures at scope entry, before a last read can release a view.
Reversing the rows cannot make an overlapping transfer valid. A view
parameter alone gives no proof of disjointness. The HIR validator checks
the same rule against resolved aliases and live bindings.
[Graph v89](NESTED-OWNED-BYTE-RECORDS-V1.md#graph-v89-and-mixed-task-scopes)
records this combination with a direct byte reader.
[Graph v90](NESTED-OWNED-BYTE-RECORDS-V1.md#graph-v90-and-sibling-views)
also tracks a second field loan when a helper selects one of two views.
The caller runs every ownership transfer in source order. The native
backend can schedule [readers before the first transfer](#readers-before-an-ownership-transfer).
A later failure does not return an owner that an earlier call consumed.

[The example](../examples/task-captures.spx) binds two disjoint ranges
of the same view before calling the two readers. Neither range copies the
payload. A second function consumes two independent buffers.

```spx
tasks {
    let a = sum(left);
    let b = sum(right);
    let c = add(a, b);
    join c
}
```

For example, the [nested record test](../tests/language/printing_web/task_captures.rs)
moves two leaves out of one `Envelope`. The caller retains the trailing
buffer. Each leaf has a different field path even though both end in
`payload`. Moving either leaf a second time is an error.

```spx
tasks {
    let a = consume(packet.left.payload);
    let b = consume(packet.right.payload);
    let c = combine(a, b);
    join c
}
```

All three backends consume owners synchronously in declaration order.
The interpreter and Web backend also run these borrowed calls in order.
The native executable can give several readers the same storage. It
copies just the pointer and length into the task frame. The parent keeps
the bytes live and immutable through the join, including when a reader
fails. For an external root the host must already guarantee a valid,
immutable buffer for the entire call.

A function can own the buffer and start its readers directly. For example,
after `let view = bytes_as_slice(owner);`, bind a range and pass it to
two readers.

```spx
let window = byte_range(view, 1usize, 4usize);
tasks {
    let a = sum(window);
    let b = sum(window);
    let c = add(a, b);
    join c
}
```

With a native byte cleanup plan, the queued scope must have at least one
eligible reader. The caller can retain `Bytes` and flat or nested records
that pass the HIR byte-record checks. For example, the caller can bind
`let view = bytes_as_slice(owner.left.payload);` before the range above.
The frame holds the slice descriptor. The caller keeps the whole record,
including its unread siblings, and its original cleanup flags.

The compiler requires the shared epilogue and checks that every queued call
has a failure exit with the same ordered finalizers. A missing exit,
different order or lexical cleanup context keeps the scope serial.
A worker never owns the allocation or changes a cleanup flag. The parent
runs the existing cleanup after the last join.

### Reading multiple byte windows

A pure monomorphic reader returning ``i64`` can take two or more named
``borrow Slice<u8>`` arguments. The eight-argument limit includes scalars.
For example, one task can compare two windows of a packet while a second
task checks the same reference against a different window.

```spx
tasks {
    let n = add(base, 1);
    let a = compare(first, n, reference);
    let b = compare(second, n, reference);
    let total = add(a, b);
    join total
}
```

Windows may overlap and the same view can occupy several positions.
When another row transfers an owner, every view must have a proven
disjoint origin at entry, even if its last use precedes the move.
A violation identifies both arguments with ``SPX-T399``. The checker
still refuses a transfer and a borrow in a single call. Multiple-view
calls execute in source order on the interpreter, native and Web targets.
They add no native worker eligibility or new nested-record graph profile.

Graph and context use ``captures`` for a call with multiple views or
owners. The array has one object per capture in argument order, with the same fields
as the single ``capture`` object. Each ``argument`` counts all parameters,
including scalars. Repeated aliases have distinct spans and positions.
The result of an earlier task remains a separate dependency.

### Seed a native byte fold

The native worker accepts the exact indexed fold in `sum` above. The
index starts at zero and advances by one while below `byte_len(view)`.
Each iteration matches `byte_get` at that index, converts the byte to
`i64` and updates an accumulator with one checked arithmetic operation.
The one-parameter fold starts with a literal. For a seeded fold, take one
extra by-value `i64` in either position and initialize the accumulator
directly from it, as in `let mut total = seed;`. The seed can come from an
earlier scalar task. In this example both readers wait for `initial`.

```spx
tasks {
    let initial = add(1, 2);
    let a = sum(initial, left);
    let b = sum(initial, right);
    let result = add(a, b);
    join result
}
```

The example splits four bytes with values 10, 11, 10 and 11 into equal
halves. Each reader adds 21 to its own seed of 3, giving a total of 48.
An extra input, computed initializer or different stride keeps the fold
on the caller. No other calls, effects or contracts are admitted
in that reader. The compiler charges the maximum length plus one call
against the task limit. If **any** input exceeds 65,536 bytes, the entire
scope runs on the caller. Only the ordinary native profile can dispatch
shared readers. Stream epochs, resource adapters and arbitrary loops
remain outside that profile. An already started reader drains on
cancellation. The parent publishes the earliest failure after joining.

[Worker probes](../tests/language/printing_web/task_reader_workers.rs)
check overlapping execution, descriptor identity and joins, including
denied startup and a single worker. [Backend cases](../tests/language/printing_web/task_reader_parity.rs)
cover results, failure, a different stride and native oversized fallback.

The [owned-buffer probe](../tests/language/printing_web/task_reader_cleanup.rs)
uses three readers of one range. Test-only wrappers compare each byte load
with its original allocation address, hold the readers between loads and
require one release per allocation after all started threads join. For
a nested record built in declaration order, this includes the trailing
buffer, the right payload and the left payload in that order. The cases include
a denied second thread start and a division by zero while other readers
are active. A later addition overflow cannot replace the earlier failure.
Only the instrumented native run observes physical reads, joins and frees.

### Readers before an ownership transfer

Consider two views and a separate owned buffer `body`.

```spx
tasks {
    let a = sum(first_view);
    let b = sum(second_view);
    let c = size(body);
    let result = combine_three(a, b, c);
    join result
}
```

The native queue may run the first two readers concurrently. Both join
before `size` can consume `body`. If either reader fails, the parent
still owns `body` and follows its existing failure cleanup. If `size`
fails, the ordinary call boundary already transferred the buffer.
The parent evaluates the remaining calls once in source order.

Dispatch requires at least two eligible readers before the first move.
Every earlier row, including any scalar helper, must pass the usual
queue checks. A move first, a single reader before a move or an
ineligible earlier row keeps this mixed scope serial. The compiler never
schedules a second group after the first move. The interpreter and
WebAssembly continue to use source order.

The local [native probes](../tests/language/printing_web/task_reader_cleanup.rs)
observed two readers on the original allocation and required every join
before entry to the owning callee. They covered denied startup, competing
reader failures and failures inside and after the consuming call, both
for separate buffers and for sibling leaves. The [backend checks](../tests/language/printing_web/task_reader_parity.rs)
covered both reader orders, the result 42 and division by zero.

The existing loan and cleanup plans remain authoritative.
Moving an owner twice or failing the mixed-scope check produces `SPX-T399` with
the conflicting arguments, including separate columns on a single line.
Ordinary move and loan diagnostics also apply.
An exclusive mutable view, local future, closure or host handle does not
gain task admission through this rule.

Graph and agent context expose `capture.source`, the argument span, mode
and argument number. For a projected move, `capture.projections` lists
the stable field IDs in order from that root to the leaf. The pair of
root and path identifies the owner. A whole binding omits the path.
An owner names the exact call commit and callee
cleanup plan. A shared capture names the point after the call as the end of
the argument borrow. An outer view may remain live for later reads. No
extra cleanup or release is inferred from capture order.

### Using a view after joining

If an enclosing expression still reads a byte view after a task scope,
the owner must survive the join. Moving it in a task gives `SPX-T265`
at the transfer, with the loan location, even when earlier tasks do
unrelated work. This applies to an alias or subrange too. A separate
field of the same record can still move. See the [outer loan cases](../tests/language/printing_web/task_outer_loans.rs)
for both task orders and ordinary nested blocks.

### Moving records into tasks

A pure `fn(own R) -> i64` may take an entire byte record or a complete
record field. A nongeneric caller can move separate fields without
unpacking them when both the enclosing owner and `R` are monomorphic
records of checked scalars, owned buffers and other such records.

```spx
tasks {
    let a = score(packet.left);
    let b = score(packet.right);
    let c = add(a, b);
    join c
}
```

The caller retains any untouched siblings. A view of
`packet.right.payload` may accompany a move of `packet.left`.
A move of `packet.right` or `packet` overlaps the view. The same
prefix rule forbids moving a subtree alongside a move of its leaf.
Both task orders report `SPX-T399` with the conflicting sites.

These calls run on the caller in source order. The ordinary call commit
transfers every owned leaf of the selected record together. An earlier
failure leaves an unstarted transfer with the caller. A failure after
commit follows the callee's cleanup plan. The native reader queue accepts
no record owners. Resources and host handles remain outside this rule.

A whole binding can also be a [flat concrete generic record](CONCRETE-GENERIC-OWNED-BYTE-RECORDS-V1.md).
For example, two tasks can each take a different `Pair<Bytes, bool>`.
Both caller and callee must be nongeneric. Substituting the concrete
arguments must give at least one stored `Bytes` field and only buffers or
admitted Copy scalars. A type argument used only as a phantom cannot
supply an owner. The callee must take the exact instance. A partially
moved value cannot be handed off, and a live view into any field conflicts
with the transfer. This extension does not move nested generic records.
See the [concrete capture tests](../tests/language/printing_web/task_generic_captures.rs).

For a record field, `capture.projections` stops at that field. A whole
binding has no projections. See [Graph v91](NESTED-OWNED-BYTE-RECORDS-V1.md#graph-v91-and-task-record-transfers)
for the combination with a projected loan and a direct byte reader.

### Moving several owners into one task

One consuming task can take two or more owners. Each is a buffer, a byte
field or a record that could move into a task on its own. Scalars count
toward the same limit of eight arguments.

```spx
tasks {
    let a = join_parts(packet.left.payload, 1, packet.right);
    let b = size(packet.trailing);
    let c = add(a, b);
    join c
}
```

The owners of a call must be disjoint from each other and from every
owner that another task moves. Passing `packet` with `packet.left`, or
the same buffer twice, gives `SPX-T399` at the later argument and labels
the earlier one. A view in another task must be separate from all of them.
One call still cannot take both an owner and a view (`SPX-T398`).

Arguments stage left to right and transfer together at the call commit.
If an earlier task fails, the caller keeps every owner of the unstarted
call. If the callee fails after the commit, its cleanup plan settles them
all. The `captures` array lists each owner with its path, argument and
commit parameter. These calls run on the caller in source order. A scope
whose first transfer takes several owners does not use the native queue,
even for readers declared before it. See the [cases](../tests/language/printing_web/task_multi_owner_captures.rs).

## Owned byte pipelines

[The pipeline example](../examples/task-pipeline.spx) declares this second
form of task scope. An owned input passes through 2 to 32 pure calls.
Each argument names the complete owner. No stage can project, borrow, duplicate
or retain a previous result. The producer and up to 30 transforms return
owned `Bytes`. The final consumer returns the `i64` selected by the join.
For a direct producer-to-consumer pipeline, omit the middle binding below
and call `consume(a)`. For longer chains, pass each result to the next
transform and the last result to the consumer.

The ordinary allocation limits apply to the entire chain. For example,
repeating the example's dynamic copy 30 times exceeds the worst-case
payload budget (`SPX-T267`). The [32-stage test](../tests/language/printing_web/pipeline.rs)
instead increments one byte in each transform using a mutable local and
[same-owner replacement](BYTE-BUFFER-RENEWAL-V1.md).

```spx
tasks {
    let a = produce(input);
    let b = transform(a);
    let c = consume(b);
    join c
}
```

The interpreter, native and Web backends execute a single chain in source
order. Ownership commits at each ordinary call. Graph and context tasks
include a `transfer` with `mode: "own"`, the source value ID, `commit: "call"`
and the argument span. The parser rejects cycles and forward references
(`SPX-P199`). The verifier refuses other channel topologies (`SPX-T398`)
and the HIR validator checks each edge again. With no backward edge,
no empty-capacity channel and no user-controlled endpoint, a closed chain
cannot wait permanently on another endpoint in the chain.

### Running a batch from Rust

```rust
use semaprax::structured_tasks::pipeline::{Cancellation, Config, End, Pipeline};
let pipeline = Pipeline::prepare(&program, "pipeline.process").unwrap();
let config = Config { workers: 2, capacity: 1, byte_limit: 64, max_steps: 100_000 };
let report = pipeline.run(config, vec![vec![4, 2, 7], vec![]],
    &Cancellation::new(), |index, value| {
        println!("{index} returned {value}");
        true
    }).unwrap();
assert_eq!(report.end, End::Complete);
assert_eq!(report.values, [4, 0]);
```

Here `program` is the resolved example. The interpreter adapter accepts
an explicitly identified wrapper whose whole body is that chain on its
only parameter. It rejects wrapper contracts and extra work (`SPX-H009`).
Each stage must pass retained-call admission with an explicit identity
and a pure, non-suspending call tree. Stage contracts, checked failure and
cleanup apply on each invocation. The interpreter copies payloads into
and out of a fresh evaluation. Only owned buffers cross channel boundaries.
Native and Web batch execution is unsupported.

One producer sends to one through four workers in rotation. Each worker
reads a private input lane and writes a private output lane. Each worker
runs all transforms on its item in order, or forwards the producer's output
directly when there are none. Each transform gets its own step budget.
The worker checks cancellation before each transform and checks the byte
limit on each result, even if a later transform could shrink it. A failure
of any intermediate call is reported as `Stage::Transform`. The number
of queues and threads depends on the worker count alone. The consumer
on the calling thread selects ready output lanes in rotation, skips empty
ones and buffers out-of-order results by input index. Each endpoint stays
inside the call. A full sender or empty receiver sleeps on a condition
variable. Closing ends sends and permits draining to EOF. A send commits
under the queue lock at insertion. A refused sender still owns its value
and drops it. Cancellation wakes all waiters and drops queued messages
outside locks. Active evaluations drain and all threads join before return.

- A batch contains at most 256 items. Each buffer is bounded by the smaller
  of 65,536 bytes and the lane byte limit. Oversized inputs and invalid
  configurations fail before dispatch. Oversized stage results fail the item.
- Each lane holds 1 to 64 messages and 1 to 1,048,576 payload bytes at most,
  as configured. Zero-length and failure messages still cost a slot. Peaks
  in each report are per lane. Inputs, active calls and the reorder buffer
  are separate from queued bytes. The reorder buffer has at most 256 entries
  and at most 16 MiB of payload. Each stage gets 1 to 1,000,000 steps.
- The consumer visits the contiguous prefix in order. A failed stage skips
  downstream work on that item. The earliest failed index stops publication.
  Returning false or panicking ends delivery after the value offered to the
  observer. Cancellation is cooperative between stages and at publication.
  A host callback that never returns can delay shutdown indefinitely. Use a
  fresh token per run. No retry or rollback of observer effects is implied.

Run the `printing_web::pipeline::` language tests and the
`structured_tasks::pipeline::queue::` library tests for this profile.

### Transforming one buffer in place

A Rust host can [assign disjoint ranges](STRUCTURED-TASKS-RUNTIME-V1.md#transforming-disjoint-byte-ranges-from-rust)
of one vector to pure checked SEMAPRAX byte callbacks. Rust owns the exclusive
slices throughout. The source callback receives two scalar values.

## Cooperative search

A [Rust-hosted binary search](TASK-CHECKPOINTS-V1.md) can tighten a child
work budget and stop on an external cancellation request. The generated
replay uses explicit entry and join checks with ordinary task expressions.

## Inspection

The AST marks the bindings with `LetSyntax::Task`. A resolved task
is a `ResolvedStatement::Let` with `task: true`, an immutable typed
result, a checked call and a source span. The HIR validator rechecks
the complete scope, including the final place read. Edges are derived
from resolved value IDs. Source strings do not authorize any work.

Graph and agent-context function facts with task scopes have an
additive `task_scopes` array. Each `semaprax.task-scope.v1` fact names
the scope expression, reference schedule, joined value, source spans and tasks.
Each task records its value ID, name, call ID, callee ID, result type,
declaration span and dependencies. A dependency identifies the earlier
task, zero-based argument position and read span. Spans are half-open
source byte offsets. Expression and value IDs are revision scoped.
The fact counts toward the context byte budget. A truncated page never
returns a partial task graph for a function.

## Focused checks

```sh
cargo test --locked --offline -p semaprax --test language --test project -- scoped_task native_task_graph:: --test-threads=1
```
