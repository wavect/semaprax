// Instrument direct allocator calls in the generated C translation unit.
// Counts requested bytes, including any reallocations, across the process.
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>

static size_t requests, requested_bytes;
static void *metered_malloc(size_t n) {
    ++requests;
    requested_bytes += n;
    return malloc(n);
}
static __attribute__((unused)) void *metered_calloc(size_t count, size_t width) {
    ++requests;
    requested_bytes += count * width;
    return calloc(count, width);
}
static __attribute__((unused)) void *metered_realloc(void *old, size_t n) {
    ++requests;
    requested_bytes += n;
    return realloc(old, n);
}
__attribute__((destructor)) static void report_requests(void) {
    fprintf(stderr, "%zu %zu\n", requests, requested_bytes);
}
#define malloc metered_malloc
#define calloc metered_calloc
#define realloc metered_realloc
