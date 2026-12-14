#undef malloc
#undef calloc
#undef realloc
#undef free

#if defined(SPX_TEST_OUTCOME) && defined(SPX_VEC_AUTHORITY_CAPACITY)
#define SPX_TEST_CAPACITY SPX_VEC_AUTHORITY_CAPACITY
#define SPX_TEST_AUTHORITY vec_authority
#endif

int main(void) {
    struct spx_status_entry entries[32];
    struct spx_context context = {0};
    if (!spx_context_init(&context, 17, entries, 32, NULL, NULL, NULL)) return 1;
    for (unsigned i = 0; i < SPX_TEST_ROUNDS; ++i) {
        const int64_t sentinel = SPX_TEST_SENTINEL;
        int64_t result = sentinel;
        uint32_t before = context.status_arena.length;
        uint64_t allocated = spx_test_total_allocations;
        uint64_t freed = spx_test_total_frees;
        spx_test_refusals = 0;
        spx_status_token status = spx_decl_6170702e6d61696e(&context, &result);
        if (SPX_TEST_CODE == SPX_STATUS_SUCCESS) {
            if (status != SPX_STATUS_SUCCESS || result != SPX_TEST_VALUE ||
                context.status_arena.length != before) return 2;
        } else {
            const struct spx_normalized_status *entry = spx_status_resolve(&context, status);
            if (status == SPX_STATUS_SUCCESS || result != sentinel || !entry ||
                entry->code != SPX_TEST_CODE || strcmp(entry->domain_id, SPX_TEST_DOMAIN) ||
                context.status_arena.length != before + 1) return 3;
        }
        if (spx_test_live || context.call_depth != 0 ||
            spx_test_total_allocations - allocated != spx_test_total_frees - freed) return 4;
#ifdef SPX_TEST_ALLOCATIONS
        if (spx_test_total_allocations - allocated != SPX_TEST_ALLOCATIONS) return 7;
#endif
#ifdef SPX_TEST_CAPACITY
        for (uint32_t j = 0; j < SPX_TEST_CAPACITY; ++j)
            if (context.SPX_TEST_AUTHORITY[j].live) return 5;
#endif
        if (spx_test_refusals != (sizeof(SPX_TEST_REFUSE) > 1)) return 6;
    }
    return 0;
}
