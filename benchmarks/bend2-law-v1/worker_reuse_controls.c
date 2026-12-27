/* Untimed only. Counter reads follow the actual wait and join. */
#include <assert.h>
static void check_run(unsigned failures, bool refuse, uint32_t depth) {
    const unsigned count = sizeof(expected_inputs) / sizeof(expected_inputs[0]);
    /* Fail on the last job so repeated successful dispatches precede failure. */
    fail_mask = failures;
    refuse_start = refuse;
    expected_depth = depth + 3;
    attempts = starts = dispatched = drained = joins = destroyed = 0;
    calls[0] = calls[1] = 0;
    struct spx_status_entry entry = {0};
    struct spx_context parent = {0};
    assert(spx_context_init(&parent, UINT64_C(73), &entry, 1, NULL, NULL, NULL));
    parent.call_depth = depth;
    int64_t result = -1;
    spx_status_token status = trial_entry(&parent, &result);
    assert(!trial_owner && parent.call_depth == depth);
    assert(attempts == 1 && starts == (unsigned)!refuse && joins == starts);
    assert(destroyed == 1 && dispatched == (refuse ? 0 : count) && drained == dispatched);
    assert(calls[0] == count && calls[1] == count - (refuse && (failures & 1)));
    if (!failures) {
        assert(!status && result == EXPECTED && !parent.status_arena.length);
    } else {
        const struct spx_normalized_status *s = spx_status_resolve(&parent, status);
        const struct spx_status_detail *d = spx_status_resolve_detail(&parent, status);
        assert(result == -1 && parent.status_arena.length == 1 && status == 1);
        assert(s && s->domain_id == entry.domain_storage);
        assert(!strcmp(s->domain_id, "semaprax.arithmetic.v1"));
        assert(s->status_class == SPX_STATUS_CLASS_ARITHMETIC);
        assert(s->code == ((failures & 1) ? 1u : 2u));
        assert(d && !strcmp(d->failure_operation, (failures & 1) ? "left" : "right"));
    }
    printf("%u %u %u %u %u %u %u %u %u %u %u %u %lld\n",
           failures, (unsigned)refuse, depth, attempts, starts, dispatched, drained,
           joins, destroyed, calls[0], calls[1], status, (long long)result);
}

/* Drive the same private worker at different incoming depths. Each call
 * has a fresh parent arena, including after a right-side failure. */
static void mixed(void) {
    struct trial_scope scope = {0};
    trial_owner = &scope;
    direct_probe = true;
    refuse_start = false;
    attempts = starts = dispatched = drained = joins = destroyed = 0;
    calls[0] = calls[1] = 0;
    const unsigned depths[] = {7, 255, 0, 256, 2, 1};
    const unsigned faults[] = {0, 2, 3, 0, 1, 0};
    for (unsigned i = 0; i < 6; ++i) {
        struct spx_status_entry entry = {0};
        struct spx_context parent = {0};
        assert(spx_context_init(&parent, UINT64_C(73), &entry, 1, NULL, NULL, NULL));
        parent.call_depth = expected_depth = depths[i];
        fail_mask = faults[i];
        int64_t a = -101, b = -102;
        bool right = true;
        spx_status_token status = spx_scoped_pair(&parent, LOW, 8, HIGH, 13, &a, &b, &right);
        assert(parent.call_depth == depths[i] && calls[0] == i + 1 && calls[1] == i + 1);
        assert(right == (faults[i] == 2));
        if (faults[i] || depths[i] == SPX_MAX_CALL_DEPTH) {
            assert(status == 1 && b == -102);
            /* The left temporary may have been filled on right failure.
             * The emitted caller withholds the pair and eventual result. */
            assert(a == (right ? 4 : -101));
            if (!faults[i]) assert(entry.status.status_class == SPX_STATUS_CLASS_ADAPTER);
        } else {
            assert(!status && a == 4 && b == 7);
        }
    }
    trial_close(&scope);
    assert(!trial_owner && attempts == 1 && starts == 1 && joins == 1 && destroyed == 1);
    assert(dispatched == 6 && drained == 6);
    printf("mixed %u %u %u %u %u %u %u %u\n", attempts, starts, dispatched, drained,
           joins, destroyed, calls[0], calls[1]);
}

int main(void) {
    check_run(0, false, 0);
    check_run(0, true, 5);
    check_run(1, false, 8);
    check_run(2, false, 11);
    check_run(3, false, 15);
    check_run(3, true, 19);
    check_run(0, false, SPX_MAX_CALL_DEPTH - 4);
    mixed();
    return 0;
}
