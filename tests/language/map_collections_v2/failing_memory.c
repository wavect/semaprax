/* Counts the live blocks. The allocation number `test_left` from now on fails. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static long test_live, test_left, test_failed;
static void *test_admit(void *block) {
    if (block != NULL) ++test_live;
    return block;
}
static int test_refuses(void) {
    if (test_left == 0 || --test_left != 0) return 0;
    ++test_failed;
    return 1;
}
static __attribute__((unused)) void *test_malloc(size_t size) {
    return test_refuses() ? NULL : test_admit(malloc(size));
}
static __attribute__((unused)) void *test_calloc(size_t count, size_t size) {
    return test_refuses() ? NULL : test_admit(calloc(count, size));
}
static __attribute__((unused)) void test_free(void *block) {
    if (block != NULL) --test_live;
    free(block);
}
#define malloc test_malloc
#define calloc test_calloc
#define free test_free
