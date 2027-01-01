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

static struct allocation allocations[9];
static unsigned allocation_count;
static unsigned release_count;
static unsigned released[9];

static void *observed_malloc(size_t size, const char *caller) {
    void *pointer = malloc(size);
    if (pointer != NULL && strcmp(caller, "spx_bytes_copy") == 0) {
        if (allocation_count >= 9 || size != 1 + allocation_count % 3) abort();
        if (allocation_count % 3 == 0 && release_count != allocation_count) abort();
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
            if (found == NULL || release_count >= 9) abort();
            static const unsigned char expected[3][3] = {{7}, {5, 6}, {1, 2, 3}};
            if (memcmp(pointer, expected[found->size - 1], found->size) != 0) abort();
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
    const unsigned count = 3;
#else
    if (status != SPX_STATUS_SUCCESS || result != 82) return 2;
    const unsigned count = 9;
#endif
    if (allocation_count != count || release_count != count) return 3;
    for (unsigned i = 0; i < allocation_count; ++i)
        if (allocations[i].live) return 4;
    /* early return, normal return, and untouched record disposal */
    const unsigned expected[9] = {7, 1, 5, 7, 5, 1, 1, 5, 7};
    for (unsigned i = 0; i < count; ++i)
        if (released[i] != expected[i]) return 5;
    putchar('[');
    for (unsigned i = 0; i < count; ++i)
        printf(i ? ",%u" : "%u", released[i]);
    puts("]");
    return 0;
}
