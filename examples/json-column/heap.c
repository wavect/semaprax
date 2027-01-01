/* Compile only against a checked native.c emitted by scan_capture. Track
 * requested live bytes. A realloc replaces its old request in the ledger. */
#define FIXTURE_TRACK_CALLOC
#include "allocations.c"
#undef malloc
#undef calloc
#undef free

static size_t column_live, column_peak;
static void column_add(size_t n) {
    REQUIRE(n <= SIZE_MAX - column_live);
    column_live += n;
    if (column_live > column_peak) column_peak = column_live;
}

static size_t column_slot(void *p) {
    size_t i = 0;
    while (i < 512 && fixture_table[i].pointer != p) ++i;
    REQUIRE(i < 512 && fixture_table[i].size <= column_live);
    column_live -= fixture_table[i].size;
    return i;
}

static void *column_malloc(size_t n) {
    column_add(n);
    return fixture_malloc(n);
}

static void *column_calloc(size_t count, size_t n) {
    void *p = fixture_calloc(count, n);
    column_add(count * n);
    return p;
}

static void *column_realloc(void *p, size_t n) {
    if (!p) return column_malloc(n);
    REQUIRE(n > 0);
    size_t i = column_slot(p);
    void *q = realloc(p, n);
    REQUIRE(q != NULL);
    fixture_table[i] = (struct fixture_allocation){q, n};
    column_add(n);
    return q;
}

static void column_free(void *p) {
    if (p) column_slot(p);
    fixture_free(p);
}

#define malloc column_malloc
#define calloc column_calloc
#define realloc column_realloc
#define free column_free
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
    REQUIRE(spx_context_init(&ctx, 1, entries, 32, NULL, NULL, NULL));
    REQUIRE(spx_decl_6170702e6d61696e(&ctx, &result) == SPX_STATUS_SUCCESS);
    REQUIRE(!fixture_live && !column_live && result == 0);
    printf("%zu\n", column_peak);
    return 0;
}
