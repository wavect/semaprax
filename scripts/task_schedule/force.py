"""Force one emitted C unit through one recorded schedule, in memory.

The schedule is first accepted by ``replay.py``, then baked into the unit as
integers. The program runs each real task on the calling thread at its recorded
dispatch and withholds the result until its recorded settlement. Recorded
overlap is therefore reproduced in the queue state, not in time. Status
publication after the graph is the ordinary emitted code.

One stderr line reports the outcome:

    SPX_REPLAYED                  every event matched and the graph closed
    SPX_DIVERGED <event_index>    first mismatch; the process exits 125

A second graph is a divergence, reported at the event in progress or, after the
first graph closed, at one past the last event. In that later case both lines
appear, so accept a run only if it has SPX_REPLAYED and no SPX_DIVERGED. A
program that never enters the task queue prints neither line.
"""

from replay import replay

_KINDS = ("open", "dispatch", "success", "failure", "cancel", "drain", "join",
          "cleanup", "close")

_TYPES = r'''/* Forced schedule. Developer instrumentation, never emitted by the compiler. */
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>

enum spx_force_kind {
    SPX_FORCE_OPEN, SPX_FORCE_DISPATCH, SPX_FORCE_SUCCESS, SPX_FORCE_FAILURE,
    SPX_FORCE_CANCEL, SPX_FORCE_DRAIN, SPX_FORCE_JOIN, SPX_FORCE_CLEANUP,
    SPX_FORCE_CLOSE
};

struct spx_force_event {
    enum spx_force_kind kind;
    int slot;
    uint32_t ready, pending, succeeded, active, limit; /* Before the event. */
};

'''

_RUNNER = r'''
static atomic_flag spx_force_claimed = ATOMIC_FLAG_INIT;
static atomic_uint spx_force_position; /* The event in progress. */

static _Noreturn void spx_force_diverged(void) {
    fprintf(stderr, "SPX_DIVERGED %u\n", atomic_load(&spx_force_position));
    _Exit(125);
}

static void spx_force_require(bool condition) {
    if (!condition) spx_force_diverged();
}

static void spx_force_run(
    uint32_t count, const uint32_t *dependencies,
    bool (*run)(void *data, uint32_t index), void *data, uint32_t *first_failure
) {
    (void)spx_task_run; /* Replaced here, but still part of the unit. */
    spx_force_require(!atomic_flag_test_and_set(&spx_force_claimed));
    spx_force_require(count == SPX_FORCE_TASKS);
    for (uint32_t index = 0; index < count; ++index)
        spx_force_require(dependencies[index] == spx_force_dependencies[index]);

    /* Only the scheduling fields are used. No thread or lock exists. */
    struct spx_task_queue queue = {
        .dependencies = dependencies,
        .pending = spx_task_below(count), .limit = count
    };
    uint32_t started = 0, running = 0, passed = 0; /* Bit sets of tasks. */
    uint32_t settled[SPX_FORCE_TASKS], settled_count = 0;

    for (uint32_t position = 0; position < SPX_FORCE_EVENTS; ++position) {
        const struct spx_force_event *event = &spx_force_events[position];
        uint32_t index = event->slot < 0 ? 0u : (uint32_t)event->slot;
        uint32_t task = UINT32_C(1) << index;
        uint32_t ready = spx_task_ready(&queue);
        atomic_store(&spx_force_position, position);
        spx_force_require(ready == event->ready && queue.pending == event->pending &&
                          queue.succeeded == event->succeeded &&
                          queue.active == event->active && queue.limit == event->limit);
        switch (event->kind) {
        case SPX_FORCE_OPEN:
            break;
        case SPX_FORCE_DISPATCH:
            spx_force_require((ready & (~ready + 1u)) == task && !(started & task) &&
                              queue.active < SPX_FORCE_WORKERS);
            queue.pending &= ~task;
            ++queue.active;
            started |= task;
            running |= task;
            /* The result stays private until the recorded settlement. */
            if (run(data, index)) passed |= task;
            break;
        case SPX_FORCE_SUCCESS:
        case SPX_FORCE_FAILURE:
            spx_force_require((running & task) && settled_count < SPX_FORCE_TASKS &&
                              ((passed & task) != 0) == (event->kind == SPX_FORCE_SUCCESS));
            running &= ~task;
            --queue.active;
            settled[settled_count++] = index;
            if (passed & task) queue.succeeded |= task;
            else if (index < queue.limit) queue.limit = index;
            break;
        case SPX_FORCE_CANCEL:
            spx_force_require(index == queue.limit);
            queue.pending &= spx_task_below(index);
            break;
        case SPX_FORCE_DRAIN:
            spx_force_require(!queue.pending);
            break;
        case SPX_FORCE_JOIN:
            spx_force_require(!queue.pending && !queue.active && !running);
            break;
        case SPX_FORCE_CLEANUP:
            spx_force_require(settled_count && settled[settled_count - 1u] == index &&
                              (started & task));
            --settled_count;
            started &= ~task;
            break;
        case SPX_FORCE_CLOSE:
            spx_force_require(!started && !settled_count &&
                              queue.limit == SPX_FORCE_FIRST_FAILURE);
            break;
        }
    }
    atomic_store(&spx_force_position, SPX_FORCE_EVENTS);
    *first_failure = queue.limit;
    fputs("SPX_REPLAYED\n", stderr);
}

'''

# Both are whole lines of task_dispatch.c, in this order.
_DEFINITION = "static bool spx_task_execute(void *data, uint32_t index) {\n"
_CALL = "    spx_task_run(count, dependencies, spx_task_execute, &invocation, failed);\n"


def _offset(text, marker):
    # Anchor to a line start so that a longer line cannot match.
    found = ("\n" + text).count("\n" + marker)
    if found != 1:
        raise ValueError(f"expected one runtime line {marker.strip()!r}, found {found}")
    return ("\n" + text).index("\n" + marker)


def _tables(dependencies, workers, events, first_failure):
    """Render accepted data. Only integers and fixed enum names reach C."""
    rows = []
    for _sequence, kind, slot, *state in events:
        name = f"SPX_FORCE_{_KINDS[_KINDS.index(kind)].upper()}"
        masks = ", ".join(f"UINT32_C({value:d})" for value in state)
        rows.append(f"    {{{name}, {slot:d}, {masks}}},\n")
    masks = ", ".join(f"UINT32_C({mask:d})" for mask in dependencies)
    return "".join((
        f"#define SPX_FORCE_TASKS {len(dependencies):d}u\n",
        f"#define SPX_FORCE_WORKERS {workers:d}u\n",
        f"#define SPX_FORCE_EVENTS {len(events):d}u\n",
        f"#define SPX_FORCE_FIRST_FAILURE {first_failure:d}u\n",
        f"static const uint32_t spx_force_dependencies[SPX_FORCE_TASKS] = {{{masks}}};\n",
        "static const struct spx_force_event spx_force_events[SPX_FORCE_EVENTS] = {\n",
        *rows,
        "};\n",
    ))


def force(text: str, dependencies: list[int], workers: int, events: list[list]) -> str:
    """Return ``text`` with its task graph bound to one recorded schedule.

    Raises ``ValueError`` if ``replay`` rejects the schedule, if the unit is
    already instrumented, or if an expected runtime line is missing, repeated
    or out of order.
    """
    report = replay(dependencies, workers, events)
    if any(name in text for name in ("spx_force_", "SPX_FORCE_", "spx_probe_")):
        raise ValueError("unit is already instrumented; pass the plain emitted C")
    definition, call = _offset(text, _DEFINITION), _offset(text, _CALL)
    if call < definition:
        raise ValueError("task queue call precedes spx_task_execute")
    return "".join((
        text[:definition],
        _TYPES, _tables(dependencies, workers, events, report["first_failure"]), _RUNNER,
        text[definition:call],
        _CALL.replace("spx_task_run", "spx_force_run"),
        text[call + len(_CALL):],
    ))
