#include <stdint.h>
#include <stdlib.h>
#include <string.h>

static uint64_t spx_test_live_allocations;
static uint64_t spx_test_total_allocations;

static void *spx_test_malloc(size_t size, const char *caller) {
    void *payload = malloc(size);
    if (payload && strcmp(caller, "spx_bytes_copy") == 0) {
        ++spx_test_live_allocations;
        ++spx_test_total_allocations;
    }
    return payload;
}

static void spx_test_free(void *payload, const char *caller) {
    if (payload && strcmp(caller, "spx_bytes_drop") == 0) {
        if (!spx_test_live_allocations) abort();
        --spx_test_live_allocations;
    }
    free(payload);
}

#define malloc(size) spx_test_malloc((size), __func__)
#define free(ptr) spx_test_free((ptr), __func__)
