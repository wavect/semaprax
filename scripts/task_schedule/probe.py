"""Add schedule probes to one emitted C unit, in memory.

The probes record what ``task_queue.c`` does, while it holds its own lock. They
never choose a task or change queue state, but they do add time under the lock,
so an instrumented run can take a different valid schedule from a plain one.

At process exit the instrumented program writes one line to stderr:

    SPX_SCHEDULE {"events":[...],"dependencies":[...],"wakes":[...],"workers":4,"started":3}

Event rows are described in ``replay.py``. Each wait row records the next event ordinal,
the ready mask and +1 on entry or -1 on return. Spurious returns are recorded too.

``cleanup`` rows release slots that only the trace holds, in reverse settlement
order. Admitted tasks have no owned values, so no source finalizer runs there.

A second task graph, an overfull buffer or an inconsistent trace ends the
process with status 125 and one ``SPX_SCHEDULE_ERROR`` line instead. A program
that never enters the queue, or that aborts, writes no schedule line.
"""

_HELPERS = r'''/* Schedule probe. Developer instrumentation, never emitted by the compiler. */
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>

/* Each of 32 tasks has at most a dispatch, settlement, cancel and cleanup.
   The scope adds open, drain, join and close. */
#define SPX_PROBE_EVENTS 132u
/* Spurious wakeups have no fixed bound, so exceeding this is an error. */
#define SPX_PROBE_WAKES 1024u

struct spx_probe_event {
    const char *kind;
    int slot;
    uint32_t ready, pending, succeeded, active, limit;
};

/* Written under the queue lock, or while only the calling thread exists. */
static struct {
    struct spx_probe_event events[SPX_PROBE_EVENTS];
    uint32_t wakes[SPX_PROBE_WAKES][3];
    uint32_t dependencies[32], settled[32];
    uint32_t count, started, event_count, wake_count, settled_count;
    uint32_t held; /* Slots dispatched and not yet cleaned up. */
    bool drained, closed;
} spx_probe;
static atomic_flag spx_probe_claimed = ATOMIC_FLAG_INIT;

static _Noreturn void spx_probe_fail(const char *reason) {
    fprintf(stderr, "SPX_SCHEDULE_ERROR %s\n", reason);
    _Exit(125);
}

static void spx_probe_record(
    const struct spx_task_queue *queue, const char *kind, int slot
) {
    if (spx_probe.closed) spx_probe_fail("event after close");
    if (spx_probe.event_count == SPX_PROBE_EVENTS)
        spx_probe_fail("event buffer is full");
    spx_probe.events[spx_probe.event_count++] = (struct spx_probe_event){
        .kind = kind, .slot = slot, .ready = spx_task_ready(queue),
        .pending = queue->pending, .succeeded = queue->succeeded,
        .active = queue->active, .limit = queue->limit
    };
}

static void spx_probe_report(void) {
    if (!spx_probe.closed) spx_probe_fail("exit before close");
    fputs("SPX_SCHEDULE {\"events\":[", stderr);
    for (uint32_t index = 0; index < spx_probe.event_count; ++index) {
        const struct spx_probe_event *event = &spx_probe.events[index];
        fprintf(stderr, "%s[%lu,\"%s\",%d,%lu,%lu,%lu,%lu,%lu]",
                index ? "," : "", (unsigned long)index, event->kind, event->slot,
                (unsigned long)event->ready, (unsigned long)event->pending,
                (unsigned long)event->succeeded, (unsigned long)event->active,
                (unsigned long)event->limit);
    }
    fputs("],\"dependencies\":[", stderr);
    for (uint32_t index = 0; index < spx_probe.count; ++index)
        fprintf(stderr, "%s%lu", index ? "," : "",
                (unsigned long)spx_probe.dependencies[index]);
    fputs("],\"wakes\":[", stderr);
    for (uint32_t index = 0; index < spx_probe.wake_count; ++index)
        fprintf(stderr, "%s[%lu,%lu,%d]", index ? "," : "",
                (unsigned long)spx_probe.wakes[index][0],
                (unsigned long)spx_probe.wakes[index][1],
                spx_probe.wakes[index][2] ? 1 : -1);
    fprintf(stderr, "],\"workers\":%u,\"started\":%u}\n",
            (unsigned)SPX_TASK_WORKERS, (unsigned)spx_probe.started);
}

static void spx_probe_open(const struct spx_task_queue *queue, uint32_t count) {
    if (atomic_flag_test_and_set(&spx_probe_claimed))
        spx_probe_fail("more than one task graph ran");
    if (atexit(spx_probe_report)) spx_probe_fail("cannot register the report");
    spx_probe.count = count;
    for (uint32_t index = 0; index < count; ++index)
        spx_probe.dependencies[index] = queue->dependencies[index];
    spx_probe_record(queue, "open", -1);
}

static void spx_probe_wait(const struct spx_task_queue *queue, bool entering) {
    if (spx_probe.closed) spx_probe_fail("wakeup after close");
    if (spx_probe.wake_count == SPX_PROBE_WAKES)
        spx_probe_fail("wakeup buffer is full");
    uint32_t *wake = spx_probe.wakes[spx_probe.wake_count++];
    wake[0] = spx_probe.event_count;
    wake[1] = spx_task_ready(queue);
    wake[2] = entering;
}

static void spx_probe_dispatch(const struct spx_task_queue *queue, uint32_t index) {
    spx_probe_record(queue, "dispatch", (int)index);
    spx_probe.held |= UINT32_C(1) << index;
}

static void spx_probe_settle(
    const struct spx_task_queue *queue, uint32_t index, bool success
) {
    spx_probe_record(queue, success ? "success" : "failure", (int)index);
    if (spx_probe.settled_count == 32u) spx_probe_fail("too many settlements");
    spx_probe.settled[spx_probe.settled_count++] = index;
}

/* Called after each change that can remove the last pending task. */
static void spx_probe_drain(const struct spx_task_queue *queue) {
    if (queue->pending || spx_probe.drained) return;
    spx_probe.drained = true;
    spx_probe_record(queue, "drain", -1);
}

/* Called once every worker thread has been joined. */
static void spx_probe_finish(const struct spx_task_queue *queue) {
    spx_probe.started = queue->started;
    spx_probe_record(queue, "join", -1);
    while (spx_probe.settled_count) {
        uint32_t index = spx_probe.settled[--spx_probe.settled_count];
        uint32_t task = UINT32_C(1) << index;
        if (!(spx_probe.held & task)) spx_probe_fail("slot is not held at cleanup");
        spx_probe_record(queue, "cleanup", (int)index);
        spx_probe.held &= ~task;
    }
    if (spx_probe.held) spx_probe_fail("slot is still held after cleanup");
    spx_probe_record(queue, "close", -1);
    spx_probe.closed = true;
}

'''

# (marker, text inserted before it, text inserted after it), in unit order.
# Every marker is a whole line of task_queue.c or task_dispatch.c.
_HOOKS = (
    ("static void *spx_task_loop(void *arg) {\n", _HELPERS, ""),
    ("            spx_task_check(pthread_cond_wait(&queue->changed, &queue->lock));\n",
     "            spx_probe_wait(queue, true);\n",
     "            spx_probe_wait(queue, false);\n"),
    ("        queue->pending &= ~task;\n",
     "        spx_probe_dispatch(queue, index);\n", ""),
    ("        ++queue->active;\n",
     "", "        spx_probe_drain(queue);\n"),
    ("        --queue->active;\n",
     "        spx_probe_settle(queue, index, success);\n", ""),
    # The cancel row shows the lowered limit and the work about to be dropped.
    ("            queue->pending &= spx_task_below(index);\n",
     '            spx_probe_record(queue, "cancel", (int)index);\n',
     "            spx_probe_drain(queue);\n"),
    ("    (void)spx_task_loop(&queue);\n",
     "    spx_probe_open(&queue, count);\n", ""),
    # Follows the pthread_join loop and the runtime's own undrained check.
    ("    *first_failure = queue.limit;\n",
     "    spx_probe_finish(&queue);\n", ""),
    # Nothing to insert: the unit must route task graphs through this queue.
    ("    spx_task_run(count, dependencies, spx_task_execute, &invocation, failed);\n",
     "", ""),
)


def instrument(text: str) -> str:
    """Return ``text`` with schedule probes added.

    Raises ``ValueError`` unless each expected runtime line occurs exactly once
    and in order, or if the unit already contains probes.
    """
    if "spx_probe_" in text or "SPX_SCHEDULE" in text:
        raise ValueError("unit already contains schedule probes")
    parts = []
    end = 0
    for marker, before, after in _HOOKS:
        # Anchor to a line start so that a longer line cannot match.
        found = ("\n" + text).count("\n" + marker)
        if found != 1:
            raise ValueError(f"expected one runtime line {marker.strip()!r}, found {found}")
        start = ("\n" + text).index("\n" + marker)
        if start < end:
            raise ValueError(f"runtime line {marker.strip()!r} is out of order")
        parts += [text[end:start], before, marker, after]
        end = start + len(marker)
    parts.append(text[end:])
    return "".join(parts)
