// Untimed checks for the wide-modulus native shortcut and its fallback.
#include <assert.h>
#include <stdint.h>
#include <string.h>

#ifdef SPX_FIXED_INCREMENT
#define MODULUS INT64_C(8796093022151)
#else
#define MODULUS INT64_C(281474976710597)
#endif
static unsigned hits;
#define SPX_NO_ENTRY_WRAPPER
#include "instrumented.c"
#define fold spx_decl_666f6c64732e666f6c64

static void check(int64_t seed, unsigned expected_hits, uint32_t failure) {
    const int64_t modulus = MODULUS;
    struct spx_status_entry entry;
    struct spx_context ctx = {0};
    assert(spx_context_init(&ctx, 1, &entry, 1, NULL, NULL, NULL));
    ctx.call_depth = 2;
    int64_t result = INT64_MIN;
    hits = 0;
    spx_status_token status = fold(&ctx, seed, &result);
    assert(hits == expected_hits && ctx.call_depth == 2);
    if (failure) {
        assert(status == 1 && ctx.status_arena.length == 1);
        assert(strcmp(entry.status.domain_id, "semaprax.arithmetic.v1") == 0);
        assert(entry.status.code == failure && result == INT64_MIN);
        return;
    }
    assert(status == SPX_STATUS_SUCCESS && ctx.status_arena.length == 0);
    for (int64_t n = 12000000; n > 0;) {
        --n;
#ifdef SPX_FIXED_INCREMENT
        seed = (seed * 31 + 17) % modulus;
#else
        seed = (seed * 31 + n) % modulus;
#endif
    }
    assert(result == seed);
}

int main(void) {
    const int64_t modulus = MODULUS;
    check(0, 1, 0);
    check(1, 1, 0);
    check(17, 1, 0);
    check(modulus - 1, 1, 0);
    check(modulus / 2, 1, 0);
    check(modulus / 3, 1, 0);
    check(-1, 0, 0);
    check(-modulus + 1, 0, 0);
    check(modulus, 0, 0);
    check(modulus + 17, 0, 0);
    check(INT64_MAX, 0, 3);
    // Multiplication fits; the first addition overflows.
    check(INT64_MAX / 31, 0, 1);
    return 0;
}
