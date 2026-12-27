#define _POSIX_C_SOURCE 200809L
#include <inttypes.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#define CHECK(x) do { if (!(x)) { fprintf(stderr, "line %d failed: %s\n", __LINE__, #x); abort(); } } while (0)
struct spx_context;
typedef uint32_t spx_status_token;
#define SPX_STATUS_SUCCESS 0
#define spx_map_failure_v1(ctx, code) (abort(), 1u)
#define spx_string_memory_failure_v1(ctx) (abort(), 1u)
static _Noreturn void spx_runtime_invariant_failure(const char *msg) {
    fprintf(stderr, "%s\n", msg);
    abort();
}
/* STRING */
static void spx_string_drop(char *p) { free(spx_string_header_v10(p)); }

/* MODEL */
static int order[CAPACITY], shape, shuffled;
static model_entry queries[2 * CAPACITY];
static const char *names[] = {"mixed", "shared", "ties", "shrink"};

static void put(const char *key, int len) {
    int pos;
    CHECK(len >= 0 && len < KEY - 1 && model_len < CAPACITY);
    if (model_find(key, len, &pos)) return;
    memmove(model + pos + 1, model + pos, (model_len - pos) * sizeof(*model));
    model[pos].len = len;
    memcpy(model[pos].key, key, len);
    ++model_len;
}

static int compare_keys(const void *x, const void *y) {
    const model_entry *a = x, *b = y;
    int diff = memcmp(a->key, b->key, a->len < b->len ? a->len : b->len);
    return diff ? diff : a->len - b->len;
}

static void setup(void) {
    model_len = 0;
    seed = UINT64_C(0x5412894543);
    char key[KEY];
    if (shape == 0) {
        put("", 0); put("a", 1); put("a\0", 2); put("a\0b", 3);
        put("\xc3\xa9", 2); put("\xf0\x9f\x99\x82", 4);
        put("abcdefgh", 8); put("abcdefgh\0", 9);
        for (round_now = 0; round_now < 800; ++round_now) put(key, some_key(key));
    } else {
        for (int i = 0; i < (shape == 3 ? 192 : 640); ++i) {
            if (shape == 2) {
                put(key, snprintf(key, KEY, "group-%c/abcdefghijklmnop/%04d", 'a' + i % 2, i));
            } else {
                memset(key, 'x', 70);
                put(key, 70 + snprintf(key + 70, KEY - 70, "%04d", 2 * i));
            }
        }
        if (shape == 3) put("z", 1);
    }
    for (int i = 0; i < model_len; ++i) {
        order[i] = i;
        model[i].value = i + 1;
        queries[2 * i] = model[i];
        model_entry *miss = &queries[2 * i + 1];
        *miss = model[i];
        int pos;
        do {
            CHECK(miss->len < KEY);
            miss->key[miss->len++] = '\x1f';
        } while (model_find(miss->key, miss->len, &pos));
        miss->value = -1;
    }
    qsort(queries, 2 * model_len, sizeof(*queries), compare_keys);
    if (shuffled) {
        for (int i = model_len - 1 - (shape == 3); i > 0; --i) {
            int j = next_random() % (i + 1), tmp = order[i];
            order[i] = order[j]; order[j] = tmp;
        }
        for (int i = 2 * model_len - 1; i > 0; --i) {
            int j = next_random() % (i + 1);
            model_entry tmp = queries[i];
            queries[i] = queries[j]; queries[j] = tmp;
        }
    }
}

static uint64_t now(void) {
    struct timespec t;
    CHECK(clock_gettime(CLOCK_MONOTONIC, &t) == 0);
    return t.tv_sec * UINT64_C(1000000000) + t.tv_nsec;
}
static struct metrics { uint64_t orders, ties, side, prefix, suffix, leads, refresh; } work;
static uint64_t probe(uint64_t x) { ++work.side; return x; }
static uint64_t refresh(uint64_t x) { ++work.refresh; return x; }
static int prefix_cmp(const void *a, const void *b, size_t n) {
    ++work.prefix;
    return memcmp(a, b, n);
}
static int suffix_cmp(const void *a, const void *b, size_t n) {
    ++work.suffix;
    return memcmp(a, b, n);
}
static void counts(struct metrics m) {
    printf("{\"orders\":%"PRIu64",\"ties\":%"PRIu64",\"side\":%"PRIu64
           ",\"prefix\":%"PRIu64",\"suffix\":%"PRIu64",\"leads\":%"PRIu64
           ",\"refresh\":%"PRIu64"}",
           m.orders, m.ties, m.side, m.prefix, m.suffix, m.leads, m.refresh);
}

/* ARM */
static void spx_trial(int block) {
    const char *name = DRAFT ? "draft" : "current";
    spx_map_v1 map = {.capacity = CAPACITY}, *ref = NULL;
    uint64_t before = 0, after = 0, last = 0;
    work = (struct metrics){0};
    uint64_t start = now();
    for (int i = 0; i < model_len; ++i) {
#if DRAFT && COUNTED
        if (shape == 3 && i + 1 == model_len) {
            before = map.rows.shared;
            last = work.refresh;
        }
#endif
        const model_entry *q = &model[order[i]];
        CHECK(spx_map_add_text_v1(NULL, &map, q->key, q->len, q->value, true, &ref) == 0);
        CHECK(ref == &map && map.len == (uint64_t)i + 1);
    }
    uint64_t build = now() - start;
    struct metrics inserts = work;
#if DRAFT && COUNTED
    if (shape == 3) {
        after = map.rows.shared;
        last = work.refresh - last;
        CHECK(before == 64 && after == 0 && last == 192);
    }
#endif
    size_t bytes = sizeof(map) + map.rows.room * (sizeof(spx_map_chunk) + (1 + DRAFT) * sizeof(uint64_t));
    for (uint64_t i = 0; i < (map.rows.count ? map.rows.count : 1); ++i) {
        bytes += spx_rows_chunk_at(&map.rows, i)->ring.allocated *
                 (sizeof(spx_map_entry_v1) + DRAFT * sizeof(uint64_t));
    }
    for (int i = 0; i < model_len; ++i) {
        const spx_map_entry_v1 *e = spx_map_rank_v1(&map, i);
        CHECK(spx_string_length_v10(e->key) == (uint64_t)model[i].len);
        CHECK(!memcmp(e->key, model[i].key, model[i].len) && e->value == model[i].value);
    }
    work = (struct metrics){0};
    start = now();
    for (int pass = 0; pass < (COUNTED ? 1 : 32); ++pass) {
        __asm__ volatile("" ::: "memory");
        for (int i = 0; i < 2 * model_len; ++i) {
            const model_entry *q = &queries[i];
            CHECK(spx_map_get_or_text_v1(&map, q->key, q->len, -1) == q->value);
        }
    }
    uint64_t lookup = now() - start;
    if (COUNTED) {
        printf("{\"shape\":\"%s\",\"order\":\"%s\",\"name\":\"%s\",\"entries\":%d,"
               "\"bytes\":%zu,\"before_shared\":%"PRIu64",\"after_shared\":%"PRIu64
               ",\"last_refresh\":%"PRIu64",\"build\":", names[shape],
               shuffled ? "shuffled" : "sorted", name, model_len, bytes, before, after, last);
        counts(inserts);
        printf(",\"lookup\":");
        counts(work);
        puts("}");
    } else {
        printf("%s %d %"PRIu64" %"PRIu64"\n", name, block, build, lookup);
    }
    for (int i = 0; i < model_len; ++i) spx_string_drop(spx_map_rank_v1(&map, i)->key);
    spx_rows_free(&map.rows);
}
/* ARM */
int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    puts(__clang_version__);
    for (shape = 0; shape < 4; ++shape) {
        for (shuffled = 0; shuffled < 2; ++shuffled) {
            setup();
            current_audit_trial(0);
            draft_audit_trial(0);
            for (int block = -1; block < 8; ++block) {
                if (block % 2 == 0) { current_trial(block); draft_trial(block); }
                else { draft_trial(block); current_trial(block); }
            }
        }
    }
    return 0;
}
