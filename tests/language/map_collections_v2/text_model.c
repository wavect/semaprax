/* Both native maps with text keys against a sorted array. The keys share long
 * and short beginnings, so their leads are often equal and often change. In half
 * of the rounds an allocation fails now and then, which must change no entry. */
#undef malloc
#undef calloc
#undef free
#define REQUIRE(x) \
    do { \
        if (!(x)) { \
            fprintf(stderr, "line %d: %s, round %d, step %d\n", __LINE__, #x, round_now, step_now); \
            abort(); \
        } \
    } while (0)

enum { CAPACITY = 2600, STEPS = 6000, KEY = 96, WIDTH = 16 };
typedef struct { char key[KEY]; int len; int64_t value; } model_entry;
static model_entry model[CAPACITY];
static int model_len, round_now, step_now;
static uint64_t seed;

static uint64_t next_random(void) {
    seed ^= seed << 13;
    seed ^= seed >> 7;
    seed ^= seed << 17;
    return seed >> 11;
}

static bool model_find(const char *key, int len, int *at) {
    int low = 0, high = model_len;
    while (low < high) {
        const int middle = (low + high) / 2, held = model[middle].len;
        const int both = held < len ? held : len;
        int order = both == 0 ? 0 : memcmp(model[middle].key, key, (size_t)both);
        if (order == 0) order = held - len;
        if (order == 0) {
            *at = middle;
            return true;
        }
        if (order < 0) low = middle + 1; else high = middle;
    }
    *at = low;
    return false;
}

static void model_remove(int at) {
    --model_len;
    memmove(model + at, model + at + 1, (size_t)(model_len - at) * sizeof(*model));
}

static int some_key(char *key) {
    static const char *const starts[] = {
        "north-east/customer-", "south-west/order-", "customer/", "",
        "group-a/abcdefghijklmnop/", "group-b/abcdefghijklmnop/",
    };
    const unsigned bits = (unsigned)next_random(), number = (bits >> 8) % 3000;
    int len = 0;
    switch (round_now % 7) {
    case 0: return snprintf(key, KEY, "%05u", number);
    case 1: return snprintf(key, KEY, "word%u", number);
    case 2: return snprintf(key, KEY, "%s%u", starts[bits % 2], number);
    case 3: /* very short, with zeros */
        for (len = 0; len < (int)(bits % 6); ++len) key[len] = "\0a\xff"[(bits >> (8 + 2 * len)) % 3];
        return len;
    case 4: /* each a beginning of another */
        len = (int)(bits % 90);
        memset(key, 'a', (size_t)len);
        if (bits >> 8 & 1) key[len++] = (char)(bits >> 9);
        return len;
    case 5: return snprintf(key, KEY, "%s%u", starts[bits % 6], number % 600);
    default: /* zeros where a shorter text ends */
        len = 8 + (int)(bits % 6);
        memset(key, 0, (size_t)len);
        for (int at = 6; at < len; ++at) key[at] = (char)(bits >> (8 + at) & 1);
        return len;
    }
}

static uint64_t plain_lead(spx_map_text_key key, uint64_t shared) {
    uint64_t lead = 0;
    for (uint64_t at = shared; at < shared + 8; ++at)
        lead = lead << 8 | (at < key.len ? (unsigned char)key.text[at] : 0);
    return lead;
}

static void check_rows(const spx_map_rows *rows) {
    uint64_t start = 0;
    for (uint64_t at = 0; at < (rows->count == 0 ? 1 : rows->count); ++at) {
        const spx_map_chunk *chunk = spx_rows_chunk_at(rows, at);
        if (rows->count != 0) REQUIRE(rows->starts[at] == start);
        start += chunk->len;
        for (uint64_t rank = 0; rank < chunk->len; ++rank) {
            const uint64_t slot = spx_ring_slot(&chunk->ring, rank);
            const spx_map_text_key key = spx_ring_text(&chunk->ring, WIDTH, slot);
            REQUIRE(chunk->shared >= rows->shared && key.len >= chunk->shared);
            REQUIRE(memcmp(key.text, rows->prefix, (size_t)rows->shared) == 0);
            REQUIRE(chunk->ring.leads[slot] == plain_lead(key, chunk->shared));
            if (rank == 0 && rows->count != 0)
                REQUIRE(rows->firsts[at] == plain_lead(key, rows->shared));
        }
    }
    REQUIRE(start == (uint64_t)model_len);
}

static spx_map_v1 *counts;
static spx_map_v2 *typed;

static void check_all(void) {
    check_rows(counts ? &counts->rows : &typed->rows);
    for (int at = 0; at < model_len; ++at) {
        const model_entry *held = &model[at];
        const char *key = counts ? spx_map_rank_v1(counts, (uint64_t)at)->key
                                 : spx_map_rank_v2(typed, (uint64_t)at)->key.text;
        REQUIRE(spx_string_length_v10(key) == (uint64_t)held->len);
        REQUIRE(memcmp(key, held->key, (size_t)held->len) == 0);
        const int64_t value = counts ? spx_map_rank_v1(counts, (uint64_t)at)->value
                                     : spx_map_rank_v2(typed, (uint64_t)at)->value.i64;
        REQUIRE(value == held->value);
    }
}

static void erase(const char *key, int len) {
    if (counts) counts = spx_map_remove_text_v2(counts, key, (uint64_t)len);
    else typed = spx_collection_remove_text_v2(typed, key, (uint64_t)len);
}

/* The key in a block of its own size, so that a sanitizer sees a read behind it. */
static char *exact(const char *key, int len) {
    char *copy = malloc(len == 0 ? 1 : (size_t)len);
    REQUIRE(copy != NULL);
    memcpy(copy, key, (size_t)len);
    return copy;
}

static void one_round(void) {
    struct spx_status_entry entries[16];
    struct spx_context ctx = {0};
    REQUIRE(spx_context_init(&ctx, 19, entries, 16, NULL, NULL, NULL));
    const bool failing = round_now % 2 != 0;
    model_len = 0;
    if (round_now % 4 < 2) REQUIRE(!spx_map_new_v1(&ctx, CAPACITY, &counts));
    else REQUIRE(!spx_collection_new_v2(&ctx, 1, 2, CAPACITY, &typed));
    for (step_now = 0; step_now < STEPS; ++step_now) {
        char key[KEY];
        int len = some_key(key), at = 0;
        const bool erasing = next_random() % 10 < (step_now / 1000 % 3 == 2 ? 8 : 2);
        if (erasing && model_len != 0 && next_random() % 2 == 0) {
            at = (int)(next_random() % (uint64_t)model_len);
            len = model[at].len;
            memcpy(key, model[at].key, (size_t)len);
        }
        char *text = exact(key, len);
        const bool held = model_find(key, len, &at);
        if (failing && next_random() % 4 == 0) test_left = 1 + (long)(next_random() % 4);
        if (erasing) {
            erase(text, len);
            if (held) model_remove(at);
        } else {
            const long before = test_failed;
            const spx_status_token failure = counts
                ? spx_map_add_text_v1(&ctx, counts, text, (uint64_t)len, step_now, true, &counts)
                : spx_collection_put_text_v2(&ctx, typed, text, (uint64_t)len,
                      (spx_map_atom_v2){.i64 = step_now}, false, &typed);
            if (failure) {
                const struct spx_normalized_status *status = spx_status_resolve(&ctx, failure);
                REQUIRE(test_failed != before && status);
                REQUIRE(strcmp(status->domain_id, "semaprax.allocation.v1") == 0);
                ctx = (struct spx_context){0};
                REQUIRE(spx_context_init(&ctx, 19, entries, 16, NULL, NULL, NULL));
            } else {
                REQUIRE(test_failed == before);
                if (!held) {
                    memmove(model + at + 1, model + at, (size_t)(model_len - at) * sizeof(*model));
                    ++model_len;
                    memcpy(model[at].key, key, (size_t)len);
                    model[at].len = len;
                }
                model[at].value = step_now;
            }
        }
        test_left = 0;
        free(text);
        len = some_key(key);
        if (len != 0 && next_random() % 3 == 0) --len;
        text = exact(key, len);
        const int64_t wanted = model_find(key, len, &at) ? model[at].value : -7;
        const int64_t found = counts
            ? spx_map_get_or_text_v1(counts, text, (uint64_t)len, -7)
            : spx_collection_get_text_v2(
                  typed, text, (uint64_t)len, (spx_map_atom_v2){.i64 = -7}).i64;
        REQUIRE(found == wanted);
        free(text);
        if (step_now % 199 == 0) check_all();
        if (step_now % 4000 == 3999) {
            while (model_len != 0) {
                at = (int)(next_random() % (uint64_t)model_len);
                erase(model[at].key, model[at].len);
                model_remove(at);
            }
            check_all();
        }
    }
    check_all();
    if (counts) spx_map_drop_v1(counts); else spx_map_drop_v2(typed);
    counts = NULL;
    typed = NULL;
    REQUIRE(test_live == 0);
}

int main(void) {
    REQUIRE(sizeof(spx_map_entry_v1) == WIDTH && sizeof(spx_map_entry_v2) == WIDTH);
    seed = UINT64_C(88172645463325252);
    for (round_now = 0; round_now < 28; ++round_now) one_round();
    REQUIRE(test_failed > 1000);
    return 0;
}
