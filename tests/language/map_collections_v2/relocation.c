/* Each key includes a NUL and sorts by its numeric suffix. */
static char *fixture_key(unsigned n) {
    char bytes[] = {'k', 0, (char)(n / 64), (char)(n % 64)};
    return spx_string_from_literal(bytes, sizeof(bytes));
}

static spx_map_v1 *legacy;
static spx_map_v2 *typed;

static spx_status_token put_key(struct spx_context *ctx, unsigned n) {
    char *key = fixture_key(n);
    spx_status_token status;
    if (typed) {
        spx_map_atom_v2 atom = {.text = key};
        status = spx_collection_put_v2(ctx, typed, atom, atom, false, &typed);
    } else {
        status = spx_map_add_v1(ctx, legacy, key, n, true, &legacy);
    }
    spx_string_drop(key);
    return status;
}

static void remove_key(unsigned n) {
    char *key = fixture_key(n);
    if (typed)
        typed = spx_collection_remove_v2(typed, (spx_map_atom_v2){.text = key});
    else
        legacy = spx_map_remove_v2(legacy, key);
    spx_string_drop(key);
}

static void check_rank(struct spx_context *ctx, unsigned rank, unsigned n) {
    char *key = fixture_key(n);
    if (typed) {
        spx_map_atom_v2 k, v;
        REQUIRE(!spx_collection_at_v2(ctx, typed, rank, true, &k));
        REQUIRE(!spx_collection_at_v2(ctx, typed, rank, false, &v));
        REQUIRE(!spx_string_order_v1(k.text, key));
        REQUIRE(!spx_string_order_v1(v.text, key));
        spx_string_drop(k.text);
        spx_string_drop(v.text);
    } else {
        char *k;
        int64_t value;
        REQUIRE(!spx_map_key_at_v1(ctx, legacy, rank, &k));
        REQUIRE(!spx_map_value_at_v1(ctx, legacy, rank, &value));
        REQUIRE(!spx_string_order_v1(k, key));
        REQUIRE(value == n);
        spx_string_drop(k);
    }
    spx_string_drop(key);
}

static void exercise(struct spx_context *ctx, bool v2, bool reverse) {
    enum { count = 193 };
    if (v2)
        REQUIRE(!spx_collection_new_v2(ctx, 1, 1, count, &typed));
    else
        REQUIRE(!spx_map_new_v1(ctx, count, &legacy));
    /* An entry and the lead of its key. */
    size_t width = (v2 ? sizeof(spx_map_entry_v2) : sizeof(spx_map_entry_v1)) + sizeof(uint64_t);
    relocated = 0;
    for (unsigned i = 0; i < count; ++i)
        REQUIRE(!put_key(ctx, reverse ? count - 1 - i : i));
    /* Only the geometric growth copies (8 + 16 + 32 + 64 + 128). */
    REQUIRE(relocated == 248 * width);
    for (unsigned i = 0; i < count; ++i) check_rank(ctx, i, i);
    /* Rotate through every physical head, moving the shorter half for an
     * interior deletion and reinsertion on each side of the midpoint. */
    for (unsigned i = 0; i < count; ++i) {
        relocated = 0;
        remove_key(i);
        REQUIRE(!put_key(ctx, count + i));
        REQUIRE(relocated == 0);
        unsigned rank = i % 2 ? 95 : 97;
        unsigned n = i + 1 + rank;
        remove_key(n);
        REQUIRE(relocated == 95 * width);
        check_rank(ctx, rank, n + 1);
        REQUIRE(!put_key(ctx, n));
        REQUIRE(relocated == 190 * width);
        check_rank(ctx, rank, n);
    }
    for (unsigned i = 0; i < count; ++i) check_rank(ctx, i, i + count);
    relocated = 0;
    REQUIRE(!put_key(ctx, count));
    spx_status_token failure = put_key(ctx, count * 2);
    REQUIRE(failure != 0);
    const struct spx_normalized_status *status = spx_status_resolve(ctx, failure);
    REQUIRE(status && status->code == 1);
    REQUIRE(relocated == 0);
    check_rank(ctx, 0, count);
    check_rank(ctx, count - 1, 2 * count - 1);
    spx_map_drop_v1(legacy);
    spx_map_drop_v2(typed);
    legacy = NULL;
    typed = NULL;
    REQUIRE(fixture_live == 0 && fixture_allocations == fixture_frees);
}

int main(void) {
    REQUIRE(fixture_binary_stdout());
    struct spx_status_entry entries[32];
    struct spx_context ctx = {0};
    REQUIRE(spx_context_init(&ctx, 19, entries, 32, NULL, NULL, NULL));
    exercise(&ctx, true, true);
    exercise(&ctx, true, false);
    exercise(&ctx, false, true);
    exercise(&ctx, false, false);
    return 0;
}
