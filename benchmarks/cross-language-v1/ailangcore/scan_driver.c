// Include around the generated native implementation of one sorted scan.
// Only the two call sites are bracketed. No allocation hooks in timed builds.
#define _POSIX_C_SOURCE 200809L
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>

static size_t passes;
static int64_t phase[2];

#ifdef COUNTS
#define FIXTURE_TRACK_CALLOC
#include "allocations.c"
#undef malloc
#undef calloc
#undef free

static int active;
static size_t requested, live, peak;

static void charge(size_t size) {
    requested += size;
    live += size;
    if (live > peak) peak = live;
}

static void *scan_malloc(size_t size) {
    if (!active) return malloc(size);
    void *p = fixture_malloc(size);
    charge(size);
    return p;
}

static void *scan_calloc(size_t count, size_t size) {
    if (!active) return calloc(count, size);
    void *p = fixture_calloc(count, size);
    charge(count * size);
    return p;
}

static __attribute__((unused)) void *scan_realloc(void *ptr, size_t size) {
    // A resize would require tracking both the old and new storage.
    REQUIRE(!active);
    return realloc(ptr, size);
}

static void scan_free(void *ptr) {
    if (!active) { free(ptr); return; }
    if (!ptr) return;
    size_t i = 0;
    while (i < 512 && fixture_table[i].pointer != ptr) ++i;
    REQUIRE(i < 512 && fixture_table[i].size <= live);
    live -= fixture_table[i].size;
    fixture_free(ptr);
}

#define malloc scan_malloc
#define calloc scan_calloc
#define realloc scan_realloc
#define free scan_free
static void begin_scan(void) { REQUIRE(!active); active = 1; }
#else
static uint64_t start, elapsed;
static uint64_t now(void) {
    struct timespec t;
    if (clock_gettime(CLOCK_MONOTONIC, &t)) abort();
    return (uint64_t)t.tv_sec * UINT64_C(1000000000) + (uint64_t)t.tv_nsec;
}
static void begin_scan(void) { start = now(); }
#endif

static void end_scan(int64_t value) {
#ifdef COUNTS
    REQUIRE(active && !fixture_live && !live && fixture_allocations == fixture_frees);
    active = 0;
#else
    elapsed += now() - start;
#endif
    size_t i = passes / REPEATS;
    if (i > 1 || (passes % REPEATS && phase[i] != value)) abort();
    phase[i] = value;
    ++passes;
}

#define SPX_NO_ENTRY_WRAPPER
#include "native.c"
#undef malloc
#undef calloc
#undef realloc
#undef free

int main(void) {
    struct spx_status_entry entries[32];
    struct spx_context ctx = {0};
    int64_t result = -1;
    if (!spx_context_init(&ctx, 1, entries, 32, NULL, NULL, NULL)) return 1;
    if (spx_decl_6170702e6d61696e(&ctx, &result) != SPX_STATUS_SUCCESS) return 2;
    printf("%" PRId64 " %" PRId64 " %" PRId64 " %zu ", result, phase[0], phase[1], passes);
#ifdef COUNTS
    printf("%zu %zu %zu %zu\n", fixture_allocations, fixture_frees, requested, peak);
#else
    printf("%" PRIu64 "\n", elapsed);
#endif
}
