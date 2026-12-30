// Untimed native status and result checks for the contracted fold.
// The runner inserts one increment inside the shortcut in a private copy.
#include <assert.h>
#include <string.h>
static unsigned hits;
#define SPX_NO_ENTRY_WRAPPER
#include "instrumented.c"
#define fold spx_decl_666f6c64732e666f6c64

static void check(int64_t seed, unsigned expected_hits, const char *domain, uint32_t code) {
    struct spx_status_entry entry;
    struct spx_context ctx = {0};
    assert(spx_context_init(&ctx, 1, &entry, 1, NULL, NULL, NULL));
    int64_t result = INT64_MIN;
    hits = 0;
    spx_status_token token = fold(&ctx, seed, &result);
    assert(ctx.call_depth == 0 && hits == expected_hits);
    if (code) {
        assert(token == 1 && ctx.status_arena.length == 1);
        assert(entry.status.code == code && strcmp(entry.status.domain_id, domain) == 0);
        assert(result == INT64_MIN);
        if (!strcmp(domain, "semaprax.contract.v1")) {
            assert(entry.detail_attached);
            assert(!strcmp(entry.detail.failure_function, "folds.fold"));
            assert(!strcmp(entry.detail.failure_kind, code == 1 ? "requires" : "ensures"));
            assert(!strcmp(entry.detail.failure_arguments, code == 1 ? "seed = 42" : "seed = 1"));
        }
        return;
    }
    assert(token == SPX_STATUS_SUCCESS && ctx.status_arena.length == 0);
    for (int64_t n = 12000000; n > 0;) {
        seed = (seed * 31 + --n) % INT64_C(4294967296);
    }
    assert(result == seed);
}

int main(void) {
    check(17, 1, NULL, 0);
    check(42, 0, "semaprax.contract.v1", 1);
    check(1, 1, "semaprax.contract.v1", 2);
    check(-1, 0, NULL, 0);
    check(INT64_MAX, 0, "semaprax.arithmetic.v1", 3);
    check(INT64_MAX / 31, 0, "semaprax.arithmetic.v1", 1);
    return 0;
}
