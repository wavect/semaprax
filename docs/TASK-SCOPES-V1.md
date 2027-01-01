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
in scope or an earlier task result. Bind negative values, nested calls
and other computations before the scope. Multiple reads of one result
are allowed. A result becomes available only after its call succeeds.
The joined name must belong to this scope. No task handle is exposed.

The verifier uses the resolved function signature, including imports
from a locked package. Calls must be pure and take and return by-value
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
| `SPX-H006` | Inconsistent task markers, dependencies or targets in supplied HIR |

## Execution

The reference schedule visits declarations in source order. It reads
arguments left to right and completes each checked call before the next
one. All declarations on a successful path execute once, including
`extra` above. A task in an untaken branch never runs. The first failing
call selects the failure, even if a later call could also fail. All
started calls have settled at that point. No partial result is published.
Ordinary call-depth, arithmetic and execution limits remain in force.

The interpreter, native and Web implementations use their ordinary
checked block and call machinery for this schedule. This revision
makes no claim of overlapping task execution. The [native pair](SCOPED-PAIR-V1.md)
has its own execution rules. The separate [scripted model](SCOPED-TASKS-V1.md)
orders simulated work by task identity. Its schedule does not govern
these source expressions.

## Inspection

The AST marks the bindings with `LetSyntax::Task`. A resolved task
is a `ResolvedStatement::Let` with `task: true`, an immutable typed
result, a checked call and a source span. The HIR validator rechecks
the complete scope, including the final place read. Edges are derived
from resolved value IDs. Source strings do not authorize any work.

Graph and agent-context function facts with task scopes have an
additive `task_scopes` array. Each `semaprax.task-scope.v1` fact names
the scope expression, schedule, joined value, source spans and tasks.
Each task records its value ID, name, call ID, callee ID, result type,
declaration span and dependencies. A dependency identifies the earlier
task, zero-based argument position and read span. Spans are half-open
source byte offsets. Expression and value IDs are revision scoped.
The fact counts toward the context byte budget. A truncated page never
returns a partial task graph for a function.

## Focused checks

```sh
cargo test --locked --offline -p semaprax --test language --test project -- scoped_task --test-threads=1
```
