/* Include the unchanged emit_c output in this translation unit.  Only the
 * allocator calls inside it are wrapped; no cleanup plans are rewritten. */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

struct allocation {
    void *pointer;
    size_t size;
    int live;
};

#if defined(SPX_OBSERVE_LOCAL) && !defined(SPX_OBSERVE_SIZED)
#error "SPX_OBSERVE_LOCAL requires SPX_OBSERVE_SIZED"
#endif

/* Each of the three records owns three buffers. Local mode allocates one more
 * owned buffer directly after each record is constructed. */
#ifdef SPX_OBSERVE_LOCAL
#define GROUP_SIZE 4u
#else
#define GROUP_SIZE 3u
#endif
#define TOTAL_COUNT (3u * GROUP_SIZE)

static struct allocation allocations[TOTAL_COUNT];
static unsigned allocation_count;
static unsigned release_count;
static unsigned released[TOTAL_COUNT];

#if defined(SPX_OBSERVE_LOCAL)
/* Distinct lengths identify left, right, trailing and the local. */
static const size_t payload_sizes[GROUP_SIZE] = {4017, 4329, 4665, 4791};
static const unsigned char payload_bytes[GROUP_SIZE] = {7, 5, 1, 9};
#elif defined(SPX_OBSERVE_SIZED)
/* Distinct lengths identify left, right and trailing; each payload is uniform. */
static const size_t payload_sizes[GROUP_SIZE] = {4017, 4329, 4665};
static const unsigned char payload_bytes[GROUP_SIZE] = {7, 5, 1};
#else
static const size_t payload_sizes[GROUP_SIZE] = {1, 2, 3};
#endif

static int payload_matches(const void *pointer, const struct allocation *found) {
    const unsigned slot = (unsigned)(found - allocations) % GROUP_SIZE;
#ifdef SPX_OBSERVE_SIZED
    const unsigned char *bytes = pointer;
    for (size_t i = 0; i < found->size; ++i)
        if (bytes[i] != payload_bytes[slot]) return 0;
    return 1;
#else
    static const unsigned char expected[3][3] = {{7}, {5, 6}, {1, 2, 3}};
    return memcmp(pointer, expected[slot], found->size) == 0;
#endif
}

static void *observed_malloc(size_t size, const char *caller) {
    void *pointer = malloc(size);
    if (pointer != NULL && strcmp(caller, "spx_bytes_copy") == 0) {
        if (allocation_count >= TOTAL_COUNT ||
            size != payload_sizes[allocation_count % GROUP_SIZE]) abort();
        /* Earlier groups are fully released; this one has no releases until
         * all of its buffers, including any local, have been allocated. */
        if (release_count != allocation_count - allocation_count % GROUP_SIZE) abort();
        for (unsigned i = 0; i < allocation_count; ++i)
            if (allocations[i].live && allocations[i].pointer == pointer) abort();
        allocations[allocation_count++] = (struct allocation){pointer, size, 1};
    }
    return pointer;
}

static void observed_free(void *pointer, const char *caller) {
    if (pointer != NULL) {
        struct allocation *found = NULL;
        for (unsigned i = 0; i < allocation_count; ++i)
            if (allocations[i].live && allocations[i].pointer == pointer) found = &allocations[i];
        if (strcmp(caller, "spx_bytes_drop") == 0) {
            if (found == NULL || release_count >= TOTAL_COUNT) abort();
            if (!payload_matches(pointer, found)) abort();
            released[release_count++] = *(const unsigned char *)pointer;
            found->live = 0;
        } else if (found != NULL) {
            /* A tracked byte allocation must not escape through another free. */
            abort();
        }
    }
    free(pointer);
}

#define SPX_NO_ENTRY_WRAPPER 1
#define malloc(size) observed_malloc((size), __func__)
#define free(pointer) observed_free((pointer), __func__)
#include "generated.c"
#undef malloc
#undef free

int main(void) {
    struct spx_status_entry entries[16];
    struct spx_context context = {0};
    int64_t result = -1;
    if (!spx_context_init(&context, UINT64_C(99), entries, UINT32_C(16), NULL, NULL, NULL)) return 1;
    spx_status_token status = spx_decl_6170702e6d61696e(&context, &result);
#ifdef SPX_OBSERVE_OVERFLOW
    const struct spx_normalized_status *failure = spx_status_resolve(&context, status);
    if (!failure || strcmp(failure->domain_id, "semaprax.arithmetic.v1") ||
        failure->code != SPX_STATUS_ARITHMETIC_ADD_OVERFLOW || result != -1) return 2;
    const unsigned count = GROUP_SIZE;
#else
    if (status != SPX_STATUS_SUCCESS || result != 82) return 2;
    const unsigned count = TOTAL_COUNT;
#endif
    if (allocation_count != count || release_count != count) return 3;
    for (unsigned i = 0; i < allocation_count; ++i)
        if (allocations[i].live) return 4;
    /* early return (also the overflow order), normal return, and untouched
     * record disposal */
#ifdef SPX_OBSERVE_LOCAL
    const unsigned expected[TOTAL_COUNT] = {7, 9, 1, 5, 7, 5, 9, 1, 9, 1, 5, 7};
#else
    const unsigned expected[TOTAL_COUNT] = {7, 1, 5, 7, 5, 1, 1, 5, 7};
#endif
    for (unsigned i = 0; i < count; ++i)
        if (released[i] != expected[i]) return 5;
    putchar('[');
    for (unsigned i = 0; i < count; ++i)
        printf(i ? ",%u" : "%u", released[i]);
    puts("]");
    return 0;
}
