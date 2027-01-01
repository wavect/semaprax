/* Bounded recursive split for one admitted scope of exactly three nodes:
   0 is the left call, 1 is the right call and 2 combines their results.
   Both calls re-enter the enclosing function one level lower, so a nested
   scope reaches spx_split_dispatch again on whichever thread runs it.

   The outermost scope above the cutoff owns one pool in its own frame and
   names it through a thread-local pointer for the duration of that call.
   A scope hands its right call to a worker only when one is idle or can
   still be created, and then runs its left call itself. Otherwise it runs
   all three nodes in order on its own thread. There is no queue of unowned
   work: every handed call already has a thread, so a parent only ever waits
   for a call that is running, and the deepest handed call never waits.

   Each node runs at most once. A call is published to a worker only after
   its thread exists, and a published call is never run by its parent.
   The selected failure is the lowest failing node, as in source order. */
#ifndef SPX_SPLIT_FRONTIER
#define SPX_SPLIT_FRONTIER 16 /* Right calls handed out and not yet settled. */
#endif
#if SPX_SPLIT_FRONTIER < 1 || SPX_SPLIT_FRONTIER > 16
#error "SPX_SPLIT_FRONTIER must be between 1 and 16"
#endif
#ifndef SPX_SPLIT_CUTOFF
#define SPX_SPLIT_CUTOFF 2 /* Scopes at or below this depth stay inline. */
#endif
#if SPX_SPLIT_CUTOFF < 0 || SPX_SPLIT_CUTOFF > 12
#error "SPX_SPLIT_CUTOFF must be between 0 and 12"
#endif
#define SPX_SPLIT_MAX_DEPTH 12

static spx_status_token spx_split_serial(
    struct spx_context *ctx, spx_task_call call, void *frame, uint32_t *failed
) {
    for (*failed = 0; *failed < 3u; ++*failed) {
        spx_status_token status = call(ctx, *failed, frame);
        if (status != SPX_STATUS_SUCCESS) return status;
    }
    return SPX_STATUS_SUCCESS;
}

#ifdef SPX_TASK_QUEUE
#include <pthread.h>

/* Every worker gets this stack on every platform. It holds one child context
   of at most 16 KiB, then the same bounded call path as the caller. */
#ifndef SPX_SPLIT_STACK_BYTES
#define SPX_SPLIT_STACK_BYTES 1048576
#endif
#if SPX_SPLIT_STACK_BYTES < 262144 || SPX_SPLIT_STACK_BYTES > 67108864
#error "SPX_SPLIT_STACK_BYTES must be between 256 KiB and 64 MiB"
#endif
/* A test may substitute a function with the signature of pthread_create. */
#ifndef SPX_SPLIT_CREATE
#define SPX_SPLIT_CREATE pthread_create
#endif

/* One handed right call. It lives in the frame of the scope that handed it
   out, and that scope does not return before done is set. */
struct spx_split_job {
    spx_task_call call;
    void *frame;
    /* The handed call that the handing thread was itself running, or NULL. */
    struct spx_split_job *parent;
    uint32_t depth;
    /* The pool lock protects these three. */
    bool done, success, cancelled;
    struct spx_status_entry entry;
};

struct spx_split_pool {
    uint64_t nonce;
    pthread_mutex_t lock;
    pthread_cond_t work;    /* A call was handed out, or the pool is closing. */
    pthread_cond_t settled; /* Some handed call finished. */
    pthread_attr_t attributes;
    pthread_t threads[SPX_TASK_WORKERS];
    /* Calls that a claimed worker has not picked up yet. */
    struct spx_split_job *handoff[SPX_TASK_WORKERS];
    /* After the first thread is created, lock protects everything below
       except threaded, which never changes once the pool is named. */
    uint32_t handed, created, available, outstanding;
    bool may_start, stop, threaded;
};

static _Thread_local struct spx_split_pool *spx_split_current;
/* The handed call that this thread is running. NULL on the pool's owner. */
static _Thread_local struct spx_split_job *spx_split_running;

static void spx_split_check(int error) {
    if (error) spx_runtime_invariant_failure("split pool synchronization");
}

/* Observes the thread count, including the owner, and the handed calls that
   have not settled. It runs once before the first node of the outermost
   scope and after each change of either number. With a threaded pool the
   hook runs under the pool lock, so it must not block on a node. */
static void spx_split_sample(const struct spx_split_pool *pool) {
#ifdef SPX_SPLIT_SAMPLE
    SPX_SPLIT_SAMPLE(pool->created + 1u, pool->outstanding);
#endif
    (void)pool;
}

/* A fresh context and arena isolate the call. It inherits the invocation
   identity and call depth, and no imports, capabilities, trace or target
   state. Kept out of line so the context leaves the stack between calls. */
static __attribute__((noinline)) bool spx_split_run(
    const struct spx_split_pool *pool, struct spx_split_job *job
) {
    struct spx_context child = {0};
    if (!spx_context_init(&child, pool->nonce, &job->entry, 1, NULL, NULL, NULL))
        spx_runtime_invariant_failure("split worker initialization");
    child.call_depth = job->depth;
    spx_split_running = job;
    spx_status_token status = job->call(&child, 1, job->frame);
    spx_split_running = NULL;
    if (status != SPX_STATUS_SUCCESS && (status != 1 || child.status_arena.length != 1))
        spx_runtime_invariant_failure("split worker status");
    return status == SPX_STATUS_SUCCESS;
}

static void *spx_split_worker(void *arg) {
    struct spx_split_pool *pool = arg;
    spx_split_current = pool;
    spx_split_check(pthread_mutex_lock(&pool->lock));
    for (;;) {
        if (pool->handed) {
            struct spx_split_job *job = pool->handoff[--pool->handed];
            spx_split_check(pthread_mutex_unlock(&pool->lock));
            bool success = spx_split_run(pool, job);
            spx_split_check(pthread_mutex_lock(&pool->lock));
            /* The job's frame may be released once this lock is dropped. */
            job->success = success;
            job->done = true;
            --pool->outstanding;
            ++pool->available;
            spx_split_sample(pool);
            spx_split_check(pthread_cond_broadcast(&pool->settled));
        } else if (pool->stop) {
            break;
        } else {
            spx_split_check(pthread_cond_wait(&pool->work, &pool->lock));
        }
    }
    spx_split_check(pthread_mutex_unlock(&pool->lock));
    return NULL;
}

/* Whether a failed left call has made this thread's work unobservable. Every
   job on the chain is still outstanding, so its frame is live. Needs lock. */
static bool spx_split_skipped(const struct spx_split_job *job) {
    for (; job; job = job->parent)
        if (job->cancelled) return true;
    return false;
}

/* Entered with the pool lock held and one worker claimed for the right call.
   The job and its arena stay off the frame of a scope that runs inline. */
static __attribute__((noinline)) spx_status_token spx_split_parallel(
    struct spx_split_pool *pool, struct spx_split_job *self,
    struct spx_context *ctx, spx_task_call call, void *frame, uint32_t *failed
) {
    struct spx_split_job job;
    job.call = call;
    job.frame = frame;
    job.parent = self;
    job.depth = ctx->call_depth;
    job.done = job.success = job.cancelled = false;
    pool->handoff[pool->handed++] = &job;
    ++pool->outstanding;
    spx_split_sample(pool);
    spx_split_check(pthread_cond_signal(&pool->work));
    spx_split_check(pthread_mutex_unlock(&pool->lock));

    spx_status_token status = call(ctx, 0, frame);

    /* The right call holds this frame until it settles, whatever the left
       call returned. A left failure only stops scopes it has not entered. */
    spx_split_check(pthread_mutex_lock(&pool->lock));
    if (status != SPX_STATUS_SUCCESS) job.cancelled = true;
    while (!job.done)
        spx_split_check(pthread_cond_wait(&pool->settled, &pool->lock));
    spx_split_check(pthread_mutex_unlock(&pool->lock));

    if (status != SPX_STATUS_SUCCESS) {
        *failed = 0;
        return status;
    }
    if (!job.success) {
        *failed = 1;
        /* Re-home the domain bytes and the optional diagnostic detail. */
        if (!spx_status_arena_push(ctx, job.entry.status, &status) ||
            (job.entry.detail_attached &&
             !spx_status_attach_detail(ctx, status, job.entry.detail)))
            spx_runtime_invariant_failure("split failure publication");
        return status;
    }
    status = call(ctx, 2, frame);
    *failed = status == SPX_STATUS_SUCCESS ? 3u : 2u;
    return status;
}

/* One scope above the cutoff inside a threaded pool. */
static spx_status_token spx_split_scope(
    struct spx_split_pool *pool, struct spx_context *ctx,
    spx_task_call call, void *frame, uint32_t *failed
) {
    struct spx_split_job *self = spx_split_running;
    spx_split_check(pthread_mutex_lock(&pool->lock));
    if (spx_split_skipped(self)) {
        spx_split_check(pthread_mutex_unlock(&pool->lock));
        /* An ancestor's left call failed, so that ancestor discards this
           worker's context and whatever it reports. Leave through the normal
           failure route without running a node. This status is never
           selected. With no room to record it, run the scope instead. */
        struct spx_normalized_status skipped = {
            .schema = SPX_STATUS_SCHEMA_V1, .domain_id = "semaprax.split.skipped",
            .code = 1, .status_class = SPX_STATUS_CLASS_CONTRACT,
            .retryability = SPX_RETRYABILITY_FALSE
        };
        spx_status_token status;
        if (spx_status_arena_push(ctx, skipped, &status)) {
            *failed = 0;
            return status;
        }
        return spx_split_serial(ctx, call, frame, failed);
    }
    bool claimed = false;
    if (pool->outstanding < SPX_SPLIT_FRONTIER) {
        if (pool->available) {
            --pool->available;
            claimed = true;
        } else if (pool->may_start) {
            /* The new thread blocks on this lock until the call is handed
               to it. A failed start is not retried in this invocation. */
            if (SPX_SPLIT_CREATE(&pool->threads[pool->created], &pool->attributes,
                                 spx_split_worker, pool)) {
                pool->may_start = false;
            } else {
                claimed = true;
                if (++pool->created == SPX_TASK_WORKERS - 1u) pool->may_start = false;
            }
        }
    }
    if (claimed) return spx_split_parallel(pool, self, ctx, call, frame, failed);
    spx_split_check(pthread_mutex_unlock(&pool->lock));
    /* Nested scopes ask again, so capacity that returns is still used. */
    return spx_split_serial(ctx, call, frame, failed);
}

static bool spx_split_open(struct spx_split_pool *pool) {
    if (pthread_mutex_init(&pool->lock, NULL)) return false;
    if (!pthread_cond_init(&pool->work, NULL)) {
        if (!pthread_cond_init(&pool->settled, NULL)) {
            if (!pthread_attr_init(&pool->attributes)) {
                if (!pthread_attr_setstacksize(&pool->attributes, SPX_SPLIT_STACK_BYTES))
                    return true;
                spx_split_check(pthread_attr_destroy(&pool->attributes));
            }
            spx_split_check(pthread_cond_destroy(&pool->settled));
        }
        spx_split_check(pthread_cond_destroy(&pool->work));
    }
    spx_split_check(pthread_mutex_destroy(&pool->lock));
    return false;
}

/* The outermost scope above the cutoff on a thread with no pool. A pool that
   cannot use threads is still named, so nested scopes stay inline instead of
   each trying to open a pool of its own. */
static __attribute__((noinline)) spx_status_token spx_split_root(
    struct spx_context *ctx, spx_task_call call, void *frame, uint32_t *failed
) {
    struct spx_split_pool pool = {.nonce = ctx->invocation_nonce};
    if (SPX_TASK_WORKERS > 1 && ctx->trace == NULL &&
        sizeof(struct spx_context) <= 16384 && spx_split_open(&pool))
        pool.threaded = pool.may_start = true;

    struct spx_split_pool *previous = spx_split_current;
    spx_split_current = &pool;
    spx_status_token status;
    if (pool.threaded) {
        spx_split_check(pthread_mutex_lock(&pool.lock));
        spx_split_sample(&pool);
        spx_split_check(pthread_mutex_unlock(&pool.lock));
        status = spx_split_scope(&pool, ctx, call, frame, failed);
    } else {
        spx_split_sample(&pool);
        status = spx_split_serial(ctx, call, frame, failed);
    }
    spx_split_current = previous;

    if (pool.threaded) {
        /* Every handed call settled before its scope returned. */
        spx_split_check(pthread_mutex_lock(&pool.lock));
        pool.stop = true;
        spx_split_check(pthread_cond_broadcast(&pool.work));
        spx_split_check(pthread_mutex_unlock(&pool.lock));
        for (uint32_t index = 0; index < pool.created; ++index)
            if (pthread_join(pool.threads[index], NULL))
                spx_runtime_invariant_failure("split pool join");
        if (pool.outstanding || pool.handed || pool.available != pool.created)
            spx_runtime_invariant_failure("undrained split pool");
        spx_split_check(pthread_attr_destroy(&pool.attributes));
        spx_split_check(pthread_cond_destroy(&pool.settled));
        spx_split_check(pthread_cond_destroy(&pool.work));
        spx_split_check(pthread_mutex_destroy(&pool.lock));
    }
    return status;
}
#endif

/* Runs the three nodes of one scope. depth is the remaining depth of the
   enclosing call, which its two child calls lower by one. Sets failed to the
   lowest failing node, or to 3 when all three succeeded. */
static __attribute__((unused)) spx_status_token spx_split_dispatch(
    struct spx_context *ctx, int64_t depth, spx_task_call call, void *frame,
    uint32_t *failed
) {
#ifdef SPX_TASK_QUEUE
    if (depth > SPX_SPLIT_CUTOFF && depth <= SPX_SPLIT_MAX_DEPTH) {
        struct spx_split_pool *pool = spx_split_current;
        if (pool == NULL) return spx_split_root(ctx, call, frame, failed);
        /* Another invocation's pool is never borrowed. */
        if (pool->threaded && pool->nonce == ctx->invocation_nonce)
            return spx_split_scope(pool, ctx, call, frame, failed);
    }
#endif
    (void)depth;
    return spx_split_serial(ctx, call, frame, failed);
}
