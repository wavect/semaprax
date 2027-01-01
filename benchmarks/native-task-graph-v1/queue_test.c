/* Isolated checks of the native task queue. Build once for each worker count:
     clang -std=c11 -O2 -Wall -Wextra -Werror -pthread -DSPX_TASK_WORKERS=2 \
       benchmarks/native-task-graph-v1/queue_test.c -o queue_test
   Gates hold tasks to force an interleaving. They time out, so a queue that
   cannot overlap tasks fails a check rather than hanging. */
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

#define BIT(index) (UINT32_C(1) << (index))
#define CHECK(condition) do { \
    if (!(condition)) { \
        fprintf(stderr, "%s:%d: %s\n", __FILE__, __LINE__, #condition); \
        exit(1); \
    } \
} while (0)

enum { GATE_SECONDS = 5, TOTAL_SECONDS = 120, ROUNDS = 200 };

static struct {
    /* Inputs. A task returns only once both of its gate sets are satisfied. */
    uint32_t count, failing, create_limit;
    uint32_t dependencies[32], until_entered[32], until_settled[32];
    /* Written under gate_lock. Settled means the queue lock was acquired to
       record the result, so a task released by it is recorded later. */
    uint32_t entered, succeeded, settled, order[32], entries;
    uint32_t starts[32], live, max_live;
    bool early_start, timed_out;
    /* Written under the queue lock, or by the only thread. */
    uint32_t attempts, created, joined, max_ready, max_active;
    uint32_t first_failure;
} g;
static pthread_mutex_t gate_lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t gate_changed = PTHREAD_COND_INITIALIZER;
static _Thread_local int finishing = -1;

static _Noreturn void spx_runtime_invariant_failure(const char *message) {
    fprintf(stderr, "runtime invariant: %s\n", message);
    exit(1);
}

static int test_mutex_lock(pthread_mutex_t *mutex) {
    int error = pthread_mutex_lock(mutex);
    if (!error && finishing >= 0) {
        CHECK(!pthread_mutex_lock(&gate_lock));
        g.settled |= BIT(finishing);
        finishing = -1;
        CHECK(!pthread_cond_broadcast(&gate_changed));
        CHECK(!pthread_mutex_unlock(&gate_lock));
    }
    return error;
}

static int test_create(
    pthread_t *thread, const pthread_attr_t *attributes,
    void *(*start)(void *), void *arg
) {
    ++g.attempts;
    if (g.created >= g.create_limit) return EAGAIN;
    int error = pthread_create(thread, attributes, start, arg);
    if (!error) ++g.created;
    return error;
}

static int test_join(pthread_t thread, void **result) {
    int error = pthread_join(thread, result);
    if (!error) ++g.joined;
    return error;
}

static void test_sample(uint32_t ready, uint32_t active) {
    if (ready > g.max_ready) g.max_ready = ready;
    if (active > g.max_active) g.max_active = active;
}

#define SPX_TASK_QUEUE_SAMPLE test_sample
#define pthread_mutex_lock test_mutex_lock
#define pthread_create test_create
#define pthread_join test_join
#include "../../src/codegen/native_emit/expression/task_queue.c"
#undef pthread_mutex_lock
#undef pthread_create
#undef pthread_join

static bool run_task(void *data, uint32_t index) {
    CHECK(data == &g && index < g.count);
    struct timespec deadline;
    CHECK(!clock_gettime(CLOCK_REALTIME, &deadline));
    deadline.tv_sec += GATE_SECONDS;

    CHECK(!pthread_mutex_lock(&gate_lock));
    if (g.dependencies[index] & ~g.succeeded) g.early_start = true;
    ++g.starts[index];
    if (g.entries < 32) g.order[g.entries++] = index;
    if (++g.live > g.max_live) g.max_live = g.live;
    g.entered |= BIT(index);
    CHECK(!pthread_cond_broadcast(&gate_changed));
    while (!g.timed_out && ((g.until_entered[index] & ~g.entered) ||
                            (g.until_settled[index] & ~g.settled))) {
        int error = pthread_cond_timedwait(&gate_changed, &gate_lock, &deadline);
        CHECK(!error || error == ETIMEDOUT);
        if (error) {
            g.timed_out = true; /* Release every other gate as well. */
            CHECK(!pthread_cond_broadcast(&gate_changed));
        }
    }
    bool success = !(g.failing & BIT(index));
    if (success) g.succeeded |= BIT(index);
    --g.live;
    finishing = (int)index;
    CHECK(!pthread_mutex_unlock(&gate_lock));
    return success;
}

static void reset(uint32_t count) {
    memset(&g, 0, sizeof g);
    g.count = count;
    g.create_limit = UINT32_MAX;
    finishing = -1;
}

/* Runs g and checks that exactly the expected tasks each started once. */
static void execute(uint32_t expected_starts, uint32_t expected_failure) {
    g.first_failure = UINT32_MAX;
    spx_task_run(g.count, g.dependencies, run_task, &g, &g.first_failure);
    CHECK(!g.timed_out);
    CHECK(!g.early_start);
    CHECK(g.live == 0);
    for (uint32_t index = 0; index < 32; ++index)
        CHECK(g.starts[index] == ((expected_starts >> index) & 1u));
    CHECK(g.first_failure == expected_failure);
    CHECK(g.created == g.joined);
    CHECK(g.created <= SPX_TASK_WORKERS - 1u);
    CHECK(g.max_live <= g.created + 1u);
    CHECK(g.max_active <= g.created + 1u);
    CHECK(g.max_ready <= g.count);
}

static void check_serial(void) {
    CHECK(g.created == 0 && g.max_live == 1);
    for (uint32_t index = 1; index < g.entries; ++index)
        CHECK(g.order[index - 1] < g.order[index]);
}

static void diamond(void) {
    reset(4);
    g.dependencies[1] = g.dependencies[2] = BIT(0);
    g.dependencies[3] = BIT(1) | BIT(2);
}

/* 0 -> 1 and 2 -> 3, where 1 and 2 both fail. */
static void competing_failures(void) {
    reset(4);
    g.dependencies[1] = BIT(0);
    g.dependencies[3] = BIT(2);
    g.failing = BIT(1) | BIT(2);
}

/* No gates: one thread must be able to finish every graph. */
static void test_one_thread(void) {
    uint32_t attempts = SPX_TASK_WORKERS > 1 ? 1 : 0;
    diamond();
    g.create_limit = 0;
    execute(0xf, 4);
    check_serial();
    CHECK(g.attempts == attempts && g.max_ready == 2);

    competing_failures();
    g.create_limit = 0;
    execute(BIT(0) | BIT(1), 1); /* 1 fails before 2 is claimed. */
    check_serial();
    CHECK(g.attempts == attempts);

    reset(32);
    g.create_limit = 0;
    execute(UINT32_MAX, 32);
    check_serial();
    CHECK(g.attempts == attempts && g.max_ready == 32);
}

static void test_bounds(void) {
    /* Wide: the first tasks return only once every worker holds one. */
    reset(32);
    for (uint32_t index = 0; index < SPX_TASK_WORKERS; ++index)
        g.until_entered[index] = BIT(SPX_TASK_WORKERS) - 1u;
    execute(UINT32_MAX, 32);
    CHECK(g.created == SPX_TASK_WORKERS - 1u && g.attempts == g.created);
    CHECK(g.max_live == SPX_TASK_WORKERS && g.max_active == SPX_TASK_WORKERS);
    CHECK(g.max_ready == 32);

    /* Deep: a chain never has surplus work, so it starts no thread. */
    reset(32);
    for (uint32_t index = 1; index < 32; ++index)
        g.dependencies[index] = BIT(index - 1);
    execute(UINT32_MAX, 32);
    check_serial();
    CHECK(g.attempts == 0 && g.max_ready == 1);
}

static void test_overlap(void) {
    /* Diamond: neither sibling returns until both have entered. */
    diamond();
    g.until_entered[1] = g.until_entered[2] = BIT(1) | BIT(2);
    execute(0xf, 4);
    CHECK(g.created == 1 && g.max_live == 2 && g.order[3] == 3);

    /* Chains 0 -> 2 and 1 -> 3: one chain finishes while the other's root is
       held, in both directions. */
    for (uint32_t held = 0; held < 2; ++held) {
        reset(4);
        g.dependencies[2] = BIT(0);
        g.dependencies[3] = BIT(1);
        g.until_settled[held] = BIT(3 - held);
        execute(0xf, 4);
        CHECK(g.order[3] == 2 + held);
    }
}

static void test_failures(void) {
    /* The later failure is recorded first. Task 1 is still pending below it,
       so it must run, and its failure must win. */
    competing_failures();
    g.until_settled[0] = BIT(2);
    execute(BIT(0) | BIT(1) | BIT(2), 1);

    /* The earlier failure is recorded first, while task 2 is running. */
    competing_failures();
    g.until_entered[0] = BIT(2);
    g.until_settled[2] = BIT(1);
    execute(BIT(0) | BIT(1) | BIT(2), 1);
}

/* The second creation fails. The two existing threads finish the graph. */
static void test_partial_creation(void) {
    reset(32);
    g.create_limit = 1;
    g.until_entered[0] = g.until_entered[1] = BIT(0) | BIT(1);
    execute(UINT32_MAX, 32);
    CHECK(g.attempts == 2 && g.created == 1 && g.max_live == 2);
}

int main(void) {
    alarm(TOTAL_SECONDS); /* Ends the process if the queue itself hangs. */
    for (int round = 0; round < ROUNDS; ++round) {
        test_one_thread();
        test_bounds();
        if (SPX_TASK_WORKERS > 1) {
            test_overlap();
            test_failures();
        }
        if (SPX_TASK_WORKERS > 2) test_partial_creation();
    }
    printf("task queue checks passed with %d worker(s)\n", SPX_TASK_WORKERS);
    return 0;
}
