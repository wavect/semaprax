# Record and replay native task decisions

For a finite set of declared sessions, [check for deadlock and replay a witness](flows/README.md)
without executing tasks. That profile uses its own receipt.

Use this developer tool with a trusted local SEMAPRAX compiler, Clang,
Python 3.11 or newer and a private scratch directory on a POSIX host.
It handles one [checked task scope](../../docs/TASK-SCOPES-V1.md)
in an argument-free entry function. Its only inputs are the supplied
single-file source and the selected worker bound. The graph must have no
effects or permits. A serial fallback or a scope entered zero or multiple
times cannot produce a recording.

```sh
tool=scripts/task_schedule/schedule.py
python3 -IB "$tool" record --source "$SOURCE" --compiler "$SPX" --clang "$CLANG" \
  --scratch "$SCRATCH" --workers 4 --trace "$SCRATCH/a.json"
python3 -IB "$tool" replay --source "$SOURCE" --compiler "$SPX" --clang "$CLANG" \
  --scratch "$SCRATCH" --workers 4 --trace "$SCRATCH/a.json"
python3 -IB "$tool" explore --trace "$SCRATCH/a.json" --failures 0,1 \
  --max-schedules 64 --max-steps 50000
```

Record a second run to a fresh path. Use `compare --trace a.json --other b.json`
to compare recorded results and ordering separately. Compare and explore
only read data. Neither executes callbacks. Never use a recording to choose
the compiler, source, paths or permissions. Its digests detect drift and
accidental edits. Anyone can recompute them.

## What replay checks

The driver captures the C translation unit from a real native build.
It compares a normal run against a build with callbacks inside the queue
lock. The latter can perturb timing. The trace binds source bytes, checked
graph, compiler bytes, Clang version, generated unit, provider mode,
worker limit, actual helpers started and dependency masks. The result
digest covers exit status and both output streams after removing the
probe line. No source, argument values, paths or program output appear
in the recording. Digests of predictable inputs can still be guessed.

Each event contains the ordinal, kind, slot and the ready, pending,
successful, active and failure-limit state just before the decision.
The first three state fields are bit masks. The scope uses slot −1.
Wait edges carry the next event ordinal, ready mask and +1 on entry
or −1 on return. Replay checks ordering, queue state, helper bounds,
lock handoff, waits, cancellation, drainage and reverse settlement
cleanup. The trace releases a slot once per started task after all
workers join. Pure scalar tasks have no user finalizers.

A fresh build rechecks the supplied inputs. Forced execution runs the real
callbacks on one thread in dispatch order and exposes each result to the
queue at its recorded settlement. It checks success or failure there and
compares the final published result. It cannot reproduce OS timing, thread
identity, the cause of a wakeup or a data race. A suppressed failure's
diagnostic details are outside the comparison. A malformed record, changed
input or divergent callback stops replay. Limits are 1 MiB of source,
64 KiB per record, 32 tasks, 16 workers, 132 events, 1,024 wait edges
and 120 seconds per native run. Use trusted tools and source. The build
and execution harness provides no OS sandbox.

## Model exploration

The model varies dispatch versus completion and the order in which
concurrent tasks settle. The native policy always claims the lowest
ready slot. The search tries three policies before depth-first traversal.
It reports each schedule's choices and digest, unvisited prefixes and
whether either budget cut the search short. Hard ceilings are 4,096
schedules and 1,000,000 search steps. An exhaustive report applies only
to these abstract decisions for the declared failure set.

For each schedule the model injects a deadline after opening and at each
dispatch or settlement boundary, including the attached cancel or drain.
Pending work is discarded. Running tasks finish before return. The first
source failure already observed at expiry wins, otherwise completed work
keeps success and unfinished work selects timeout. This is a fault model.
Pure CPU tasks have no live timer. The report checks for orphan work,
duplicate cleanup, late callbacks and changes to the selected outcome.

Two deliberately faulty selectors choose by settlement order. Reduction
keeps the correct and actual erroneous task, projects away the other
inputs, and searches the reduced graph for the shortest reproducer.
It checks both task deletions, both single-failure changes and a single
worker. This tests local minimality for the selection rule. It does not
shrink source code.

## Focused evidence

```sh
python3 -IB scripts/task_schedule/check.py --compiler "$SPX" --clang "$CLANG" \
  --scratch "$SCRATCH" > "$SCRATCH/check.json"
```

[Local receipt](receipt.json) from an Apple silicon Mac using the native
scheduler at `9efbfbbb37`. The [wide input](../../benchmarks/native-task-graph-v1/inputs.py)
has 16 leaves of 200,000 steps and 15 combining calls. The four-worker
run started three helpers. The first pair took 287.72 and 279.58 ms.
The next six pairs alternated order. Fresh-process median elapsed time
including startup, reporting and exit was 5.69 ms plain and 5.97 ms
recorded, about 5% higher. Trace sizes ranged from 5,239 to 5,243 bytes.
Five recordings differed in schedule from the first. All matched its
result and the independent arithmetic oracle. Timing never gates the test.

The failure case compares real division and remainder failures, forces
the later slot to settle first and refuses a re-sealed success at event 3.
All three abstract competing-failure schedules and 13 injected deadlines
were checked. Both faulty selectors have two-task witnesses in the receipt.
The suite also rejects stale source, malformed and duplicate data, invalid
masks, impossible wakes, reordered cleanup and over-budget input.

## CPU checkpoint replay

Use the [local checkpoint driver](../../benchmarks/cpu-checkpoints-v1/README.md)
built against this checkout. Supply a trusted driver and callback module.
This command runs local code and does not provide an OS sandbox.

```sh
python3 -IB scripts/task_schedule/schedule.py checkpoint-replay \
  --source benchmarks/cpu-checkpoints-v1/callbacks.spx \
  --trace benchmarks/cpu-checkpoints-v1/child.json --driver "$scratch/bench"
```

A `semaprax.task-checkpoint.v1` decision records the source digest, selected
ordinal, phase, seed, reason and bounds of a recursive CPU search. This
profile shares the schedule decoder and byte limit. It does not interpret
the task queue's native event stream. It recomputes the decision with
checked callbacks, forces a one-worker replay and reports a digest of the
portable projection. An external event is supplied as a logical cutoff
strictly inside the original budget. The driver cannot demonstrate that a
reported external event really occurred. Replay never grants I/O authority.
