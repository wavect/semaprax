/* Isolated checks of the native recursive split runtime. Build once for each
   worker count (1, 2, 4) and frontier (1, 4):
     clang -std=c11 -O2 -Wall -Wextra -Werror -pthread \
       -DSPX_TASK_WORKERS=4 -DSPX_SPLIT_FRONTIER=4 \
       benchmarks/native-split-v1/split_test.c -o split_test
   The tree has heap-style node ids: the root is 1 and the children of n are
   2n and 2n+1. Gates hold leaves to force an interleaving. They time out, so
   a runtime that cannot overlap leaves fails a check rather than hanging.
   A sequential model supplies the expected result, failure and call set. */
#define _POSIX_C_SOURCE 200809L
#include <errno.h>
#include <pthread.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#define CHECK(condition) do { \
    if (!(condition)) { \
        fprintf(stderr, "%s:%d: %s\n", __FILE__, __LINE__, #condition); \
        exit(1); \
    } \
} while (0)

enum {
    GATE_SECONDS = 5, TOTAL_SECONDS = 120, ROUNDS = 100,
    DEPTH = 7, NODES = 1 << (DEPTH + 1),
    BASE_CALL_DEPTH = 3, CODE_BASE = 1000
};

/* The parts of the generated runtime that the included files use. */
#define SPX_STATUS_SUCCESS UINT32_C(0)
#define SPX_STATUS_SCHEMA_V1 "semaprax.status.v1"
#define SPX_STATUS_CLASS_CONTRACT UINT32_C(1)
#define SPX_RETRYABILITY_FALSE UINT32_C(1)
typedef uint32_t spx_status_token;
struct spx_normalized_status {
    const char *schema, *domain_id;
    uint32_t code, status_class, retryability;
};
struct spx_status_detail {
    const char *failure_kind;
    char failure_arguments[32];
};
struct spx_status_entry {
    struct spx_normalized_status status;
    struct spx_status_detail detail;
    bool detail_attached;
};
struct spx_status_arena {
    struct spx_status_entry *entries;
    uint32_t capacity, length;
};
struct spx_import_table;
struct spx_capability_table;
struct spx_trace_buffer;
struct spx_context {
    uint64_t invocation_nonce;
    struct spx_status_arena status_arena;
    const struct spx_import_table *imports;
    const struct spx_capability_table *capabilities;
    void *target_state;
    struct spx_trace_buffer *trace;
    uint32_t call_depth;
};

static _Noreturn void spx_runtime_invariant_failure(const char *message) {
    fprintf(stderr, "runtime invariant: %s\n", message);
    exit(1);
}

static bool spx_context_init(
    struct spx_context *context, uint64_t nonce,
    struct spx_status_entry *entries, uint32_t capacity,
    const struct spx_import_table *imports,
    const struct spx_capability_table *capabilities, void *target_state
) {
    if (context->invocation_nonce || context->status_arena.entries ||
        context->status_arena.length || context->trace || context->call_depth ||
        !entries || !capacity)
        return false;
    context->invocation_nonce = nonce;
    context->status_arena.entries = entries;
    context->status_arena.capacity = capacity;
    context->imports = imports;
    context->capabilities = capabilities;
    context->target_state = target_state;
    return true;
}

static bool spx_status_arena_push(
    struct spx_context *context, struct spx_normalized_status status,
    spx_status_token *token
) {
    struct spx_status_arena *arena = &context->status_arena;
    if (!status.code || arena->length >= arena->capacity) return false;
    struct spx_status_entry *entry = &arena->entries[arena->length];
    memset(entry, 0, sizeof *entry);
    entry->status = status;
    *token = ++arena->length;
    return true;
}

static bool spx_status_attach_detail(
    struct spx_context *context, spx_status_token token,
    struct spx_status_detail detail
) {
    if (!token || token > context->status_arena.length) return false;
    struct spx_status_entry *entry = &context->status_arena.entries[token - 1u];
    if (entry->detail_attached) return false;
    entry->detail = detail;
    entry->detail_attached = true;
    return true;
}

static struct {
    /* Inputs. A leaf returns only once its gates are satisfied: rendezvous
       leaves have been live together, the named node has started, and the
       named node has dropped its call. Zero names no node. */
    uint32_t depth, rendezvous, create_limit;
    bool traced, failing[NODES];
    uint32_t until_started[NODES], until_dropped[NODES];
    /* Written by the sequential model. */
    uint32_t expected_calls[NODES], expected_combines[NODES];
    /* Written under gate_lock. Each call owns one token, dropped on exit. */
    uint32_t calls[NODES], drops[NODES], combines[NODES], owner[NODES];
    bool failed[NODES], timed_out;
    uint32_t threads, live, max_live, helper_leaves;
    uint32_t attempts, created, joined, max_started, max_outstanding;
} g;
static pthread_mutex_t gate_lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t gate_changed = PTHREAD_COND_INITIALIZER;
static _Thread_local uint32_t thread_id; /* 1 is the calling thread. */

static void gate_enter(void) { CHECK(!pthread_mutex_lock(&gate_lock)); }
static void gate_leave(void) { CHECK(!pthread_mutex_unlock(&gate_lock)); }

static __attribute__((unused)) int test_create(
    pthread_t *thread, const pthread_attr_t *attributes,
    void *(*start)(void *), void *arg
) {
    gate_enter();
    int error = EAGAIN;
    ++g.attempts;
    if (g.created < g.create_limit) {
        error = pthread_create(thread, attributes, start, arg);
        if (!error) ++g.created;
    }
    gate_leave();
    return error;
}

/* The split owns every thread here. A scope must not start a task queue too. */
static __attribute__((unused)) int unexpected_create(
    pthread_t *thread, const pthread_attr_t *attributes,
    void *(*start)(void *), void *arg
) {
    (void)thread; (void)attributes; (void)start; (void)arg;
    spx_runtime_invariant_failure("thread created outside the split pool");
}

static __attribute__((unused)) int test_join(pthread_t thread, void **result) {
    int error = pthread_join(thread, result);
    gate_enter();
    if (!error) ++g.joined;
    gate_leave();
    return error;
}

static __attribute__((unused)) void test_sample(
    uint32_t started, uint32_t outstanding
) {
    gate_enter();
    if (started > g.max_started) g.max_started = started;
    if (outstanding > g.max_outstanding) g.max_outstanding = outstanding;
    gate_leave();
}

#define SPX_SCOPED_WORKER 1
#define SPX_TASK_QUEUE 1
#define SPX_SPLIT_CREATE test_create
#define SPX_SPLIT_SAMPLE test_sample
#define pthread_create unexpected_create
#define pthread_join test_join
#include "../../src/codegen/native_emit/expression/task_queue.c"
#include "../../src/codegen/native_emit/expression/task_dispatch.c"
#include "../../src/codegen/native_emit/expression/task_split.c"
#undef pthread_create
#undef pthread_join

_Static_assert(SPX_SPLIT_CUTOFF >= 0 && SPX_SPLIT_CUTOFF <= 2,
               "the forced interleavings need a cutoff of at most 2");

/* The most right subtrees that can be outstanding at once. */
enum {
    CAPACITY = SPX_TASK_WORKERS - 1 < SPX_SPLIT_FRONTIER
        ? SPX_TASK_WORKERS - 1 : SPX_SPLIT_FRONTIER
};

static int64_t leaf_value(uint32_t id) { return (int64_t)id * 7919 % 10007; }

/* Neither commutative nor associative, so a reordered result differs. */
static int64_t combine_value(int64_t left, int64_t right) {
    return (left * 31 + right * 7 + 1) % 1000003;
}

/* Returns the node that fails first in source order, or 0. */
static uint32_t model(uint32_t id, uint32_t depth, int64_t *out) {
    ++g.expected_calls[id];
    if (!depth) {
        *out = leaf_value(id);
        return g.failing[id] ? id : 0;
    }
    int64_t left = 0, right = 0;
    uint32_t failure = model(2 * id, depth - 1, &left);
    if (!failure) failure = model(2 * id + 1, depth - 1, &right);
    if (failure) return failure;
    ++g.expected_combines[id];
    *out = combine_value(left, right);
    return g.failing[id] ? id : 0;
}

static spx_status_token record_failure(struct spx_context *ctx, uint32_t id) {
    struct spx_normalized_status status = {
        "semaprax.status.v1", "split.test", CODE_BASE + id, 1, 1
    };
    struct spx_status_detail detail = {.failure_kind = "split-test"};
    snprintf(detail.failure_arguments, sizeof detail.failure_arguments,
             "node=%u", (unsigned)id);
    spx_status_token token;
    CHECK(spx_status_arena_push(ctx, status, &token));
    CHECK(spx_status_attach_detail(ctx, token, detail));
    return token;
}

static bool leaf_released(uint32_t id) {
    uint32_t started = g.until_started[id], dropped = g.until_dropped[id];
    return g.max_live >= g.rendezvous && (!started || g.calls[started]) &&
        (!dropped || g.drops[dropped]);
}

static spx_status_token leaf(
    struct spx_context *ctx, uint32_t id, int64_t *out
) {
    struct timespec deadline;
    CHECK(!clock_gettime(CLOCK_REALTIME, &deadline));
    deadline.tv_sec += GATE_SECONDS;

    gate_enter();
    if (thread_id != 1) ++g.helper_leaves;
    if (++g.live > g.max_live) g.max_live = g.live;
    CHECK(!pthread_cond_broadcast(&gate_changed));
    while (!g.timed_out && !leaf_released(id)) {
        int error = pthread_cond_timedwait(&gate_changed, &gate_lock, &deadline);
        CHECK(!error || error == ETIMEDOUT);
        if (error) {
            g.timed_out = true; /* Release every other gate as well. */
            CHECK(!pthread_cond_broadcast(&gate_changed));
        }
    }
    --g.live;
    gate_leave();
    if (g.failing[id]) return record_failure(ctx, id);
    *out = leaf_value(id);
    return SPX_STATUS_SUCCESS;
}

struct split_frame {
    uint32_t id, depth;
    int64_t left, right, out;
    bool ran[3];
    spx_status_token status[3];
};

static spx_status_token tree(
    struct spx_context *ctx, uint32_t depth, uint32_t id, int64_t *out);

static spx_status_token combine(
    struct spx_context *ctx, struct split_frame *frame
) {
    uint32_t id = frame->id;
    gate_enter();
    ++g.combines[id];
    /* The owner combines, and only after both children have succeeded. */
    CHECK(g.owner[id] == thread_id);
    CHECK(g.drops[2 * id] == 1 && g.drops[2 * id + 1] == 1);
    CHECK(!g.failed[2 * id] && !g.failed[2 * id + 1]);
    gate_leave();
    if (g.failing[id]) return record_failure(ctx, id);
    frame->out = combine_value(frame->left, frame->right);
    return SPX_STATUS_SUCCESS;
}

static spx_status_token split_call(
    struct spx_context *ctx, uint32_t node, void *raw
) {
    struct split_frame *frame = raw;
    CHECK(node < 3 && !frame->ran[node]);
    frame->ran[node] = true;
    spx_status_token status;
    if (node == 0)
        status = tree(ctx, frame->depth - 1, 2 * frame->id, &frame->left);
    else if (node == 1)
        status = tree(ctx, frame->depth - 1, 2 * frame->id + 1, &frame->right);
    else
        status = combine(ctx, frame);
    frame->status[node] = status;
    return status;
}

static void enter_call(const struct spx_context *ctx, uint32_t id) {
    uint32_t level = 0;
    for (uint32_t rest = id; rest > 1; rest >>= 1) ++level;
    gate_enter();
    if (!thread_id) thread_id = ++g.threads;
    ++g.calls[id];
    g.owner[id] = thread_id;
    if (id > 1) {
        bool owned = g.owner[id / 2] == thread_id;
        if (id % 2 == 0)
            CHECK(owned); /* The owner of a scope runs its left child. */
        else if (owned)
            CHECK(!g.failed[id - 1]); /* Nothing starts after that fails. */
    }
    CHECK(!pthread_cond_broadcast(&gate_changed));
    gate_leave();
    /* A helper inherits identity and depth, but no authority. */
    CHECK(ctx->invocation_nonce == 77);
    CHECK(ctx->call_depth == BASE_CALL_DEPTH + level + 1);
    CHECK(ctx->status_arena.length == 0);
    if (thread_id != 1)
        CHECK(!ctx->imports && !ctx->capabilities && !ctx->target_state &&
              !ctx->trace);
}

/* Stands in for one emitted, checked recursive function. */
static spx_status_token tree(
    struct spx_context *ctx, uint32_t depth, uint32_t id, int64_t *out
) {
    ++ctx->call_depth;
    enter_call(ctx, id);
    spx_status_token status;
    if (!depth) {
        status = leaf(ctx, id, out);
    } else {
        struct split_frame frame = {.id = id, .depth = depth};
        uint32_t failed = UINT32_MAX, first = 0;
        status = spx_split_dispatch(ctx, depth, split_call, &frame, &failed);
        /* Every started child has settled, so the frame is stable here. */
        while (first < 3 && frame.ran[first] &&
               frame.status[first] == SPX_STATUS_SUCCESS)
            ++first;
        CHECK(failed == first);
        CHECK((status == SPX_STATUS_SUCCESS) == (first == 3));
        if (first < 3 && !frame.ran[first]) {
            /* Only an ancestor's failed left branch may discard a whole scope. */
            CHECK(first == 0 && status == 1 && ctx->status_arena.length == 1);
            CHECK(!strcmp(ctx->status_arena.entries[0].status.domain_id, "semaprax.split.skipped"));
        }
        if (status == SPX_STATUS_SUCCESS) *out = frame.out;
    }
    CHECK(status == SPX_STATUS_SUCCESS ||
          (status == 1 && ctx->status_arena.length == 1));
    gate_enter();
    ++g.drops[id];
    g.failed[id] = status != SPX_STATUS_SUCCESS;
    CHECK(!pthread_cond_broadcast(&gate_changed));
    gate_leave();
    --ctx->call_depth;
    return status;
}

static void reset(uint32_t depth) {
    CHECK(depth <= DEPTH);
    memset(&g, 0, sizeof g);
    g.depth = depth;
    g.create_limit = UINT32_MAX;
    g.threads = thread_id = 1;
}

/* Runs g and checks it against the sequential model. */
static void execute(void) {
    int64_t expected = 0, actual = -1;
    uint32_t failure = model(1, g.depth, &expected);

    struct spx_status_entry entry;
    struct spx_context ctx = {0};
    CHECK(spx_context_init(&ctx, 77, &entry, 1,
                           (const struct spx_import_table *)&g,
                           (const struct spx_capability_table *)&g, &g));
    ctx.call_depth = BASE_CALL_DEPTH;
    if (g.traced) ctx.trace = (struct spx_trace_buffer *)&g;
    spx_status_token status = tree(&ctx, g.depth, 1, &actual);

    CHECK(!g.timed_out);
    CHECK(g.live == 0);
    CHECK(ctx.call_depth == BASE_CALL_DEPTH);
    if (failure) {
        char arguments[32];
        snprintf(arguments, sizeof arguments, "node=%u", (unsigned)failure);
        CHECK(status == 1 && ctx.status_arena.length == 1 && actual == -1);
        CHECK(entry.status.code == CODE_BASE + failure);
        CHECK(!strcmp(entry.status.domain_id, "split.test"));
        CHECK(entry.detail_attached);
        CHECK(!strcmp(entry.detail.failure_arguments, arguments));
    } else {
        CHECK(status == SPX_STATUS_SUCCESS && actual == expected);
        CHECK(ctx.status_arena.length == 0);
    }

    /* Overlap may add later work to a failing run. It never repeats a call or
       omits one that precedes the selected failure. Without a helper, and on
       success, the calls are exactly the sequential ones. */
    bool exact = !failure || !g.created;
    for (uint32_t id = 1; id < NODES; ++id) {
        CHECK(g.calls[id] <= 1 && g.combines[id] <= 1);
        CHECK(g.drops[id] == g.calls[id]);
        CHECK(g.calls[id] >= g.expected_calls[id]);
        CHECK(g.combines[id] >= g.expected_combines[id]);
        if (exact) {
            CHECK(g.calls[id] == g.expected_calls[id]);
            CHECK(g.combines[id] == g.expected_combines[id]);
        }
    }

    CHECK(g.created == g.joined);
    CHECK(g.created <= SPX_TASK_WORKERS - 1u);
    CHECK(g.attempts <= SPX_TASK_WORKERS - 1u); /* One pool for the root. */
    CHECK(g.max_started <= SPX_TASK_WORKERS);
    CHECK(g.max_outstanding <= (uint32_t)CAPACITY);
    CHECK(g.max_live <= CAPACITY + 1u && g.max_live <= g.created + 1u);
    if (!g.created) CHECK(g.helper_leaves == 0 && g.threads == 1);
}

/* No gates: one thread must be able to finish every tree. */
static void test_one_thread(void) {
    uint32_t first = UINT32_C(1) << DEPTH;
    for (int failing = 0; failing < 2; ++failing) {
        reset(DEPTH); /* Every thread creation fails. */
        g.create_limit = 0;
        if (failing) g.failing[first + 5] = g.failing[first + 90] = true;
        execute();
        CHECK(g.created == 0 && (g.attempts > 0) == (CAPACITY > 0));

        reset(DEPTH); /* A traced invocation keeps the source order. */
        g.traced = true;
        if (failing) g.failing[first + 5] = g.failing[first + 90] = true;
        execute();
        CHECK(g.attempts == 0);
    }

    /* A scope at the cutoff is serial and needs no pool. */
    reset(SPX_SPLIT_CUTOFF);
    execute();
    CHECK(g.attempts == 0 && g.max_outstanding == 0);
}

/* No leaf returns until as many leaves as the budget allows are live at once.
   An idle helper that a descending scope fails to use therefore times out. */
static void test_balanced(void) {
    reset(DEPTH);
    g.rendezvous = CAPACITY + 1u;
    execute();
    CHECK(g.max_live == CAPACITY + 1u);
    CHECK(g.max_outstanding == (uint32_t)CAPACITY);
    if (CAPACITY > 0) {
        CHECK(g.max_started >= CAPACITY + 1u);
        CHECK(g.helper_leaves > 0);
    }

    /* Just above the cutoff only the root can hand out its right child. */
    uint32_t split = CAPACITY > 0 ? 1 : 0;
    reset(SPX_SPLIT_CUTOFF + 1);
    g.rendezvous = split + 1;
    execute();
    CHECK(g.max_live == split + 1 && g.max_outstanding == split);
    CHECK(g.helper_leaves == split << SPX_SPLIT_CUTOFF);
}

/* The first leaf of one half is held until the whole other half is done. */
static void test_skewed(void) {
    for (uint32_t held = 2; held <= 3; ++held) {
        reset(DEPTH);
        g.until_dropped[held << (DEPTH - 1)] = 5 - held;
        execute();
        CHECK(g.helper_leaves > 0);
    }
}

static void test_failures(void) {
    uint32_t left = UINT32_C(2) << (DEPTH - 1);  /* First leaf of each half. */
    uint32_t right = UINT32_C(3) << (DEPTH - 1);

    /* The left failure comes first. The running right leaf still drains. */
    reset(DEPTH);
    g.failing[left] = g.failing[right] = true;
    g.until_started[left] = right;
    g.until_dropped[right] = left;
    execute();
    CHECK(g.calls[right] == 1 && g.drops[right] == 1 && g.combines[1] == 0);

    /* The right half fails and settles first, but the left failure wins. */
    reset(DEPTH);
    g.failing[left] = g.failing[right] = true;
    g.until_dropped[left] = 3;
    execute();
    CHECK(g.failed[3] && g.combines[1] == 0);

    /* Only the right half fails. All of the left half still runs, because the
       model expects it, and the helper's failure is published. */
    reset(DEPTH);
    g.failing[right] = true;
    g.until_dropped[left] = 3;
    execute();
    CHECK(!g.failed[2] && g.combines[2] == 1 && g.combines[1] == 0);

    /* A nested combine in the left half beats an earlier right failure. */
    reset(DEPTH);
    g.failing[2] = g.failing[right] = true;
    g.until_dropped[left] = 3;
    execute();
    CHECK(g.combines[2] == 1 && g.failed[3]);

    /* The root combine fails after both halves succeed. */
    reset(DEPTH);
    g.failing[1] = true;
    g.rendezvous = 2;
    execute();
    CHECK(g.combines[1] == 1);
}

/* Any set of failing leaves and combines selects the sequential failure. */
static void test_mixed_failures(void) {
    static uint32_t random = UINT32_C(0x9e3779b9);
    for (uint32_t odds = 1; odds <= 256; odds *= 4) {
        reset(DEPTH);
        for (uint32_t id = 1; id < NODES; ++id) {
            random ^= random << 13;
            random ^= random >> 17;
            random ^= random << 5;
            g.failing[id] = random % odds == 0;
        }
        execute();
    }
}

/* The second creation fails. The two existing threads finish the tree. */
static void test_partial_creation(void) {
    reset(DEPTH);
    g.create_limit = 1;
    g.rendezvous = 2;
    execute();
    CHECK(g.attempts >= 2 && g.created == 1 && g.max_live == 2);
}

int main(void) {
    alarm(TOTAL_SECONDS); /* Ends the process if the split itself hangs. */
    for (int round = 0; round < ROUNDS; ++round) {
        test_one_thread();
        test_balanced();
        test_mixed_failures();
        if (CAPACITY > 0) {
            test_skewed();
            test_failures();
        }
        if (CAPACITY > 1) test_partial_creation();
    }
    printf("split checks passed with %d worker(s), frontier %d, cutoff %d\n",
           SPX_TASK_WORKERS, SPX_SPLIT_FRONTIER, SPX_SPLIT_CUTOFF);
    return 0;
}
