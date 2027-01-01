/* Bounded ready set for one checked task graph. Everything lives in the
   caller's frame and every thread is joined before spx_task_run returns.

   limit is the smallest failed index known so far, or count. Lowering it
   drops all pending work at or after it. Prerequisites always precede their
   dependents, so this also drops every dependent of the failure, and no
   remaining task below limit can depend on a failed task. Work below limit
   still runs, which makes the final limit independent of completion order. */
#include <pthread.h>

#ifndef SPX_TASK_WORKERS
#define SPX_TASK_WORKERS 4 /* Including the calling thread. */
#endif
#if SPX_TASK_WORKERS < 1 || SPX_TASK_WORKERS > 16
#error "SPX_TASK_WORKERS must be between 1 and 16"
#endif

struct spx_task_queue {
    const uint32_t *dependencies;
    bool (*run)(void *data, uint32_t index);
    void *data;
    pthread_mutex_t lock;
    pthread_cond_t changed;
    pthread_t threads[SPX_TASK_WORKERS];
    /* After the first thread is created, lock protects all fields below
       except threaded, which never changes. */
    uint32_t pending, succeeded; /* Bit sets of task indices. */
    uint32_t limit, active, idle, started;
    bool may_start, threaded;
};

static void spx_task_check(int error) {
    if (error) spx_runtime_invariant_failure("task queue synchronization");
}

static void spx_task_lock(struct spx_task_queue *queue) {
    if (queue->threaded) spx_task_check(pthread_mutex_lock(&queue->lock));
}

static void spx_task_unlock(struct spx_task_queue *queue) {
    if (queue->threaded) spx_task_check(pthread_mutex_unlock(&queue->lock));
}

/* The set of indices below end, for end in 0..32. */
static uint32_t spx_task_below(uint32_t end) {
    return end >= 32u ? UINT32_MAX : (UINT32_C(1) << end) - 1u;
}

static uint32_t spx_task_ready(const struct spx_task_queue *queue) {
    uint32_t ready = 0;
    for (uint32_t rest = queue->pending; rest; rest &= rest - 1u) {
        uint32_t index = (uint32_t)__builtin_ctz(rest);
        if (!(queue->dependencies[index] & ~queue->succeeded))
            ready |= UINT32_C(1) << index;
    }
    return ready;
}

/* Observes the queue just before and just after each claim. With threads the
   hook runs under this invocation's lock, so it must not block on a task.
   Separate invocations can call it concurrently. */
static void spx_task_sample(uint32_t ready, uint32_t active) {
#ifdef SPX_TASK_QUEUE_SAMPLE
    uint32_t ready_count = (uint32_t)__builtin_popcount(ready);
    SPX_TASK_QUEUE_SAMPLE(ready_count, active);
#endif
    (void)ready;
    (void)active;
}

static void *spx_task_loop(void *arg) {
    struct spx_task_queue *queue = arg;
    spx_task_lock(queue);
    while (queue->pending) {
        uint32_t ready = spx_task_ready(queue);
        if (!ready) {
            /* Only a running task can make more work ready. */
            if (!queue->threaded || !queue->active)
                spx_runtime_invariant_failure("task queue has no ready task");
            ++queue->idle;
            spx_task_check(pthread_cond_wait(&queue->changed, &queue->lock));
            --queue->idle;
            continue;
        }

        spx_task_sample(ready, queue->active);
        uint32_t index = (uint32_t)__builtin_ctz(ready);
        uint32_t task = UINT32_C(1) << index;
        ready &= ~task;
        queue->pending &= ~task;
        ++queue->active;
        spx_task_sample(ready, queue->active);

        /* Each claimant hands surplus work to one more thread, which does the
           same. A chain never starts a thread. If creation fails, existing
           threads finish the graph, and nothing already claimed is replayed. */
        if (ready && queue->idle) {
            spx_task_check(pthread_cond_signal(&queue->changed));
        } else if (ready && queue->may_start) {
            if (pthread_create(
                    &queue->threads[queue->started], NULL, spx_task_loop, queue))
                queue->may_start = false;
            else if (++queue->started == SPX_TASK_WORKERS - 1u)
                queue->may_start = false;
        }
        spx_task_unlock(queue);

        bool success = queue->run(queue->data, index);

        /* This lock also publishes the task's output to its dependents. */
        spx_task_lock(queue);
        --queue->active;
        if (success) {
            queue->succeeded |= task;
        } else if (index < queue->limit) {
            queue->limit = index;
            queue->pending &= spx_task_below(index);
        }
    }
    /* Nothing can become pending again, so release every waiting thread. */
    if (queue->idle) spx_task_check(pthread_cond_broadcast(&queue->changed));
    spx_task_unlock(queue);
    return NULL;
}

/* Runs count (1..32) tasks. Bit j of dependencies[i] names prerequisite j,
   with j < i. Each run call may write only its own output and may read the
   outputs of its prerequisites. Sets first_failure to the smallest failing
   index, or to count when every task succeeded. */
static __attribute__((unused)) void spx_task_run(
    uint32_t count, const uint32_t *dependencies,
    bool (*run)(void *data, uint32_t index), void *data, uint32_t *first_failure
) {
    if (count < 1u || count > 32u || !dependencies || !run || !first_failure)
        spx_runtime_invariant_failure("task graph bounds");
    for (uint32_t index = 0; index < count; ++index)
        if (dependencies[index] & ~spx_task_below(index))
            spx_runtime_invariant_failure("task graph dependency order");

    struct spx_task_queue queue = {
        .dependencies = dependencies, .run = run, .data = data,
        .pending = spx_task_below(count), .limit = count
    };
    /* Without threads the loop runs in index order and needs no lock. */
    if (SPX_TASK_WORKERS > 1 && count > 1u &&
        !pthread_mutex_init(&queue.lock, NULL)) {
        if (pthread_cond_init(&queue.changed, NULL))
            spx_task_check(pthread_mutex_destroy(&queue.lock));
        else
            queue.threaded = queue.may_start = true;
    }

    (void)spx_task_loop(&queue);

    /* Threads start only while work is pending, so started is final here. */
    for (uint32_t index = 0; index < queue.started; ++index)
        if (pthread_join(queue.threads[index], NULL))
            spx_runtime_invariant_failure("task queue join");
    if (queue.pending || queue.active)
        spx_runtime_invariant_failure("undrained task queue");
    if (queue.threaded) {
        spx_task_check(pthread_cond_destroy(&queue.changed));
        spx_task_check(pthread_mutex_destroy(&queue.lock));
    }
    *first_failure = queue.limit;
}
