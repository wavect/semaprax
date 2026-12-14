#include <stdint.h>
#include <stdlib.h>
#include <string.h>

// The generated translation unit follows these wrappers. Count all heap
// owners, including scalar storage used alongside owned elements.
static uint64_t spx_test_live;
static uint64_t spx_test_total_allocations;
static uint64_t spx_test_total_frees;
static size_t spx_test_refusals;

static int spx_test_refuse(const char *caller) {
#ifdef SPX_TEST_DENY_ALLOCATION
    abort();
#endif
    if (strcmp(caller, SPX_TEST_REFUSE) != 0) return 0;
    ++spx_test_refusals;
    return 1;
}

static void *spx_test_track(void *p) {
    if (p) {
        ++spx_test_live;
        ++spx_test_total_allocations;
    }
    return p;
}

static __attribute__((unused)) void *spx_test_malloc(size_t size, const char *caller) {
    if (spx_test_refuse(caller)) return NULL;
    return spx_test_track(malloc(size));
}

static __attribute__((unused)) void *spx_test_calloc(size_t count, size_t size, const char *caller) {
    if (spx_test_refuse(caller)) return NULL;
    return spx_test_track(calloc(count, size));
}

static __attribute__((unused)) void *spx_test_realloc(void *p, size_t size) {
#ifdef SPX_TEST_DENY_ALLOCATION
    abort();
#endif
    if (!p) return spx_test_track(realloc(NULL, size));
    if (!size) abort(); // realloc(p, 0) has no portable ownership outcome.
    return realloc(p, size);
}

static void spx_test_free(void *p) {
    if (p) {
        if (!spx_test_live) abort();
        --spx_test_live;
        ++spx_test_total_frees;
    }
    free(p);
}

#define malloc(size) spx_test_malloc((size), __func__)
#define calloc(n, size) spx_test_calloc((n), (size), __func__)
#define realloc(p, size) spx_test_realloc((p), (size))
#define free(p) spx_test_free(p)
