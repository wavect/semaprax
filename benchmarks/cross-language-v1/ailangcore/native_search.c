/* Compile beside one trusted, unmodified search_capture.rs native.c. */
#define _POSIX_C_SOURCE 200809L
#include <time.h>
#include "native.c"

struct search_sample {
    struct spx_context *ctx;
    const char *text, *needle;
    uint64_t n, m;
};

static int64_t find_owner(const struct search_sample *s) {
    int64_t out = INT64_MIN;
    if (spx_string_find_v1(s->ctx, s->text, spx_string_length_v10(s->text),
            s->needle, spx_string_length_v10(s->needle), 0, &out) != SPX_STATUS_SUCCESS) abort();
    return out;
}

static int64_t find_view(const struct search_sample *s) {
    int64_t out = INT64_MIN;
    if (spx_string_find_v1(s->ctx, s->text, s->n, s->needle, s->m, 0, &out)
            != SPX_STATUS_SUCCESS) abort();
    return out;
}

static int64_t contains_owner(const struct search_sample *s) {
    return spx_string_contains(s->text, s->needle);
}

static int64_t contains_view(const struct search_sample *s) {
    return spx_text_contains_v1(s->text, s->n, s->needle, s->m);
}

/* Read the target anew on every iteration. The caller cannot treat the
 * invocation as invariant, even when a wrapper is inferred to be pure. */
typedef int64_t (*search_fn)(const struct search_sample *);
static search_fn volatile dispatch[] = {find_owner, find_view, contains_owner, contains_view};

static uint64_t now_ns(void) {
    struct timespec t;
    if (clock_gettime(CLOCK_MONOTONIC, &t) != 0) abort();
    return (uint64_t)t.tv_sec * UINT64_C(1000000000) + (uint64_t)t.tv_nsec;
}

int main(void) {
    struct spx_status_entry entries[32];
    struct spx_context ctx = {0};
    if (!spx_context_init(&ctx, 19, entries, 32, NULL, NULL, NULL)) return 1;
    char a[16384], b[4096];
    size_t n, m;
    unsigned repetitions, warmup;
    long long expected;
    while (scanf("%zu %zu %u %u %lld", &n, &m, &repetitions, &warmup, &expected) == 5) {
        if (getchar() != '\n' || n > sizeof a || m > sizeof b ||
                repetitions == 0 || repetitions > 65536 || warmup > 64 ||
                fread(a, 1, n, stdin) != n || fread(b, 1, m, stdin) != m) return 2;
        char *text = spx_string_from_literal(a, n), *needle = spx_string_from_literal(b, m);
        if (!text || !needle) return 3;
        const struct search_sample sample = {&ctx, text, needle, n, m};
        for (size_t op = 0; op < sizeof dispatch / sizeof dispatch[0]; ++op) {
            const int64_t want = op < 2 ? expected : (expected >= 0);
            for (unsigned j = 0; j < warmup; ++j)
                if (dispatch[op](&sample) != want) return 4;
            const uint64_t start = now_ns();
            for (unsigned j = 0; j < repetitions; ++j)
                if (dispatch[op](&sample) != want) return 5;
            const uint64_t end = now_ns();
            if (end <= start) return 6;
            printf("%zu %lld %llu\n", op, (long long)want, (unsigned long long)(end - start));
        }
        spx_string_drop(needle);
        spx_string_drop(text);
    }
    return feof(stdin) && !ferror(stdin) ? 0 : 7;
}
