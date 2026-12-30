// Untimed runtime-step shortcut and fallback checks. The runner inserts hits.
#include <assert.h>
#include <stdint.h>
#include <string.h>

static unsigned hits;
#define SPX_NO_ENTRY_WRAPPER
#include "instrumented.c"
struct spx_trace_buffer { unsigned sentinel; };
#define fold spx_decl_666f6c64732e666f6c64
#define MODULUS INT64_C(1000003)

// Composition of x' = a*x + b*t + c (mod m), t' = t-k.
struct affine { uint64_t a, b, c, k; };
static struct affine compose(struct affine after, struct affine before) {
    const uint64_t m = (uint64_t)MODULUS;
    struct affine result = {
        after.a * before.a % m,
        (after.a * before.b + after.b) % m,
        (after.a * before.c + after.c + after.b * ((m - before.k % m) % m)) % m,
        after.k + before.k,
    };
    return result;
}

static int64_t expected_large(int64_t seed, int64_t steps) {
    const uint64_t m = (uint64_t)MODULUS;
    struct affine result = {1, 0, 0, 0};
#ifdef SPX_FIXED_INCREMENT
    struct affine power = {31, 0, 17, 1};
#else
    struct affine power = {31, 1, m - 1, 1};
#endif
    uint64_t remaining = (uint64_t)steps;
    while (remaining) {
        if (remaining & 1) result = compose(power, result);
        remaining /= 2;
        if (remaining) power = compose(power, power);
    }
    return (int64_t)((result.a * (uint64_t)seed + result.b * ((uint64_t)steps % m) + result.c) % m);
}

static void check(int64_t seed, int64_t steps, unsigned expected_hits, uint32_t failure, int traced) {
    struct spx_status_entry entry = {0};
    struct spx_context ctx = {0};
    assert(spx_context_init(&ctx, 1, &entry, 1, NULL, NULL, NULL));
    // Legacy C declares an opaque trace pointer. Exercise its non-null
    // guard without claiming to collect trace events in this profile.
    struct spx_trace_buffer trace = {0};
    if (traced) ctx.trace = &trace;
    ctx.call_depth = 2;
    int64_t result = INT64_MIN;
    hits = 0;
    spx_status_token status = fold(&ctx, seed, steps, &result);
    assert(hits == expected_hits && ctx.call_depth == 2);
    if (failure) {
        assert(status == 1 && ctx.status_arena.length == 1);
        assert(strcmp(entry.status.domain_id, "semaprax.arithmetic.v1") == 0);
        assert(entry.status.code == failure && result == INT64_MIN);
        return;
    }
    assert(status == SPX_STATUS_SUCCESS && ctx.status_arena.length == 0);
    if (steps > 1000) {
        assert(result == expected_large(seed, steps));
    } else {
        for (int64_t n = steps; n > 0;) {
            --n;
#ifdef SPX_FIXED_INCREMENT
            seed = (seed * 31 + 17) % MODULUS;
#else
            seed = (seed * 31 + n) % MODULUS;
#endif
        }
        assert(result == seed);
    }
}

int main(void) {
    check(17, INT64_MIN, 0, 0, 0);
    check(-1, -1, 0, 0, 0);
    check(17, 0, 0, 0, 0);
    check(17, 1, 0, 0, 0);
    check(17, 63, 0, 0, 0);
    check(0, 64, 1, 0, 0);
    check(MODULUS - 1, 64, 1, 0, 0);
    check(17, 65, 1, 0, 0);
    check(-1, 64, 0, 0, 0);
    check(MODULUS, 64, 0, 0, 0);
    check(INT64_MAX, 64, 0, 3, 0);
    check(INT64_MAX / 31, 64, 0, 1, 0);
    check(17, 64, 0, 0, 1);
#ifndef SPX_FIXED_INCREMENT
    const int64_t limit = INT64_MAX - (MODULUS - 1) * 31 + 1;
    check(MODULUS - 1, limit, 1, 0, 0);
    check(MODULUS - 1, limit + 1, 0, 1, 0);
#else
    check(MODULUS - 1, INT64_MAX, 1, 0, 0);
#endif
    return 0;
}
