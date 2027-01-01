# Prove progress for a finite set of session protocols

A capacity of one [can deadlock](exchange.spx) even with only two tasks.
Alice and Bob each send twice before reading. After the first two sends,
both queues are full. The second sends at lines 11 and 31 wait on each
other. With [two slots per queue](corrected.spx), every interleaving drains.

This is an opt-in proof about **declared protocols** (#4153). The
[session declarations](../../../docs/SESSION-PROTOCOL-TYPES-V1.md) are checked
and erased. The tool runs only the compiler's graph command on a private
source snapshot. It never runs a task. It does not show that an arbitrary
function, an operating system scheduler or a real channel implements the
declared protocol. Runtime channels are tracked in #4150.

## Check and replay

Use Python 3.11 or later, a trusted local compiler and a private scratch
directory. Start with a new receipt path. The same schedule tool handles
both the native recordings and this separate model profile.

```sh
D=scripts/task_schedule
for mode in flow-check flow-replay; do
  python3 -IB "$D/schedule.py" "$mode" --compiler "$SPX" --scratch "$SCRATCH" \
    --source "$D/flows/exchange.spx" --trace "$SCRATCH/exchange.json" \
    --max-states 4096 --max-steps 65536 || exit 1
done
```

A successful command reports a verdict. Only `verified` proves progress.
A refutation includes a path of zero-based task and operation indices.
Tasks sort by name and operations keep source order. The receipt contains
their source spans. The final state reports queue counts, closure and
join targets. For a cycle, `cycle_start` gives the step where repetition
begins. In [the interrupted pipeline](join.spx), Bob has exited, Alice
is blocked on the third send, and Carol cannot join Alice.

Replay uses caller-supplied paths and budgets. It rederives the checked
model, repeats the entire search, re-applies the witness through separate
queue semantics and compares the canonical receipt byte for byte. The
receipt binds source, graph, compiler, profile, verifier files, input
domain and limits. It contains no timing data. Recomputing a digest
alone cannot turn a changed verdict into a proof. These are local
consistency checks. A receipt does not authenticate its sender.

## Input profile

The module contains a dummy `@id("flow.main") fn main() -> i64 { 0 }`
and one to six sessions. Each session names one task, such as
`@id("flow.alice") session protocol "alice"`. Use short lowercase names
starting with a letter, optionally followed by letters or digits.
Only graph v48 with base v10 is admitted. Every nonterminal state
has exactly one `cancel Unit` escape to a terminal. Every ordinary
transition has one target state. Multiple transitions are alternatives.
Capabilities, cleanup actions, ownership transfers, `via` and outcome
choices are outside this model.

| Transition | Meaning |
|---|---|
| `send Q_ab_2` | Append one unit to open queue ab if it has room |
| `receive Q_ab_2` | Take one queued unit, including after close |
| `send Close_ab` | Permanently close the sender |
| `receive Eof_ab` | Continue only on a closed, empty queue |
| `receive Join_alice` | Continue when Alice reaches a terminal |
| `send Tick` | Advance one internal step |
| `receive Host_clock` | Wait for an external event with unknown progress |

Every occurrence of a queue specifies the same capacity of one to four.
Each queue has one sender and one distinct receiver. There are no other
inputs. All queues start empty and open. A task exit does not implicitly
close a queue. Cancellation is an optional atomic environment action
at each unfinished state. The remaining tasks take their terminal escapes
and discard pending units. A possible cancellation cannot rescue an
otherwise blocked schedule.

## Property and bounds

Without cancellation, **every** execution must finish with every task
terminal and every queue empty. No fairness is assumed. The search
enumerates reachable states breadth first, checks permanently blocked
tasks and orphaned messages, then detects cycles on the stored edges.
A permanent wait can coexist with a task that still moves. Host events
never fire in the verifier. A reachable external dependency precludes
proof even if another transition would succeed. A concrete deadlock
may still refute the claim with incomplete coverage.

At most eight queues, 64 states per task and 128 operations in total
are admitted. The CLI accepts at most 16,384 reachable states and
262,144 steps. Steps count ordinary edges and cancellation opportunities.
The separate cycle pass examines each stored edge at most twice. A
budget verdict is unresolved. Unsupported input fails the command.
Source is capped at 64 KiB, graph output at 1 MiB and the receipt at
512 KiB. Graph extraction has a 30-second timeout.

## Local evidence

[Six cases](../flow-results.json) on macOS arm64 with the default
budgets gave these results. State counts include distinct cancellation
settlements. Times cover exploration and its internal replay on one
run, excluding compiler startup, graph extraction and file I/O.

| Fixture | Verdict | States | Steps | µs |
|---|---|---:|---:|---:|
| [Exchange](exchange.spx) | deadlock | 5 | 8 | 220 |
| [Corrected](corrected.spx) | verified | 32 | 72 | 202 |
| [Premature exit](join.spx) | deadlock | 6 | 7 | 173 |
| [Cancellation and close](race.spx) | verified | 10 | 16 | 125 |
| [Potential infinite loop](cycle.spx) | livelock | 3 | 3 | 88 |
| [External wake](external.spx) | external | 2 | 1 | 76 |

Run `python3 -IB scripts/task_schedule/check_flow.py --compiler "$SPX" --scratch "$SCRATCH"`.
It checks replay, an altered witness and cycle, mismatched capacities,
a capacity-only source edit, budget exhaustion and a re-sealed false verdict.
