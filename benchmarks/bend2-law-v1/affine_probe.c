// Untimed controls. The driver inserts a counter in a private copy only.
#include <assert.h>
#include <stdatomic.h>
#include <string.h>
static atomic_uint fast_hits;
#define main emitted_main
#include "instrumented.c"
#undef main
#define fold spx_decl_666f6c64732e666f6c64

static void failure(struct spx_context *ctx, spx_status_token token, uint32_t code) {
    assert(token == 1 && ctx->call_depth == 0 && ctx->status_arena.length == 1);
    struct spx_normalized_status status = ctx->status_arena.entries[0].status;
    assert(strcmp(status.domain_id, "semaprax.arithmetic.v1") == 0);
    assert(status.code == code);
}

static void single(int64_t seed, uint32_t code) {
    struct spx_status_entry entry;
    struct spx_context ctx = {0};
    assert(spx_context_init(&ctx, 1, &entry, 1, NULL, NULL, NULL));
    int64_t result = -999;
    fast_hits = 0;
    spx_status_token token = fold(&ctx, seed, &result);
    assert(fast_hits == (unsigned)(seed >= 0 && seed < INT64_C(4294967296)));
    if (code) {
        failure(&ctx, token, code);
        assert(result == -999);
        return;
    }
    assert(token == SPX_STATUS_SUCCESS && ctx.call_depth == 0 && ctx.status_arena.length == 0);
    // Each successful test seed and its first product fit in i64.
    for (int64_t n = 12000000; n > 0;) {
        seed = (seed * 31 + --n) % INT64_C(4294967296);
    }
    assert(result == seed);
}

static pthread_t caller;
static atomic_bool ran_on_worker;

static spx_status_token right(struct spx_context *ctx, int64_t seed, int64_t *result) {
    ran_on_worker = !pthread_equal(caller, pthread_self());
    return fold(ctx, seed, result);
}

static void pair(int64_t seed, bool right_selected) {
    struct spx_status_entry entry;
    struct spx_context ctx = {0};
    assert(spx_context_init(&ctx, 1, &entry, 1, NULL, NULL, NULL));
    int64_t a = -999, b = -999;
    bool failed_right;
    caller = pthread_self();
    ran_on_worker = false;
    fast_hits = 0;
    spx_status_token token = spx_scoped_pair(
        &ctx, fold, seed, right, INT64_MAX, &a, &b, &failed_right);
    assert(ran_on_worker && failed_right == right_selected);
    assert(fast_hits == (unsigned)right_selected && b == -999);
    assert(a == (right_selected ? 1953391233 : -999));
    failure(&ctx, token, right_selected ? 3 : 1);
}

int main(void) {
    single(0, 0);
    single(1, 0);
    single(17, 0);
    single(4294967295, 0);
    single(4294967296, 0);
    single(-1, 0);
    single(-4294967295, 0);
    single(INT64_MAX, 3);
    single(INT64_MIN, 3);
    single(INT64_MAX / 31, 1);
    pair(1, true);
    pair(INT64_MAX / 31, false);
    puts("7 values, 3 overflows, right failure and left precedence passed");
    return 0;
}
