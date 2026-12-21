/* Test-only allocator ledger around the private generated entry. */
#include <assert.h>
#include <stdlib.h>
#include <stdio.h>
static void *live[4];
static unsigned calls, fail_at;
static void *record_alloc(size_t count, size_t width) {
    if (++calls == fail_at) return NULL;
    void *ptr = calloc(count, width);
    assert(ptr);
    for (unsigned i = 0; i < 4; ++i) {
        if (!live[i]) {
            live[i] = ptr;
            return ptr;
        }
    }
    abort();
}
static void record_free(void *ptr) {
    if (!ptr) return;
    for (unsigned i = 0; i < 4; ++i) {
        if (live[i] == ptr) {
            live[i] = NULL;
            free(ptr);
            return;
        }
    }
    abort();
}
#define calloc record_alloc
#define free record_free
#define main multiset_main
#include "entry.c"
#undef main
#undef free
#undef calloc

int main(int argc, char **argv) {
    assert(argc == 3);
    fail_at = (unsigned)atoi(argv[1]);
    int result = multiset_main();
    for (unsigned i = 0; i < 4; ++i) assert(!live[i]);
    assert(calls == (unsigned)atoi(argv[2]));
    return result;
}
