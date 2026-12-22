// Shared by the hand-written programs. With -DCHECKED every operation makes the
// same checks as SEMAPRAX and exits 1 on the first failure; without it the
// programs are plain C.
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define NOINLINE __attribute__((noinline))
// Without this, clang computes a pure call once and moves it out of the round loop.
#define KEEP() __asm__ volatile("" ::: "memory")

static __attribute__((noreturn, cold, noinline, unused)) void fail(const char *what) {
    fprintf(stderr, "%s\n", what);
    exit(1);
}

#ifdef CHECKED
static inline __attribute__((unused)) int64_t add(int64_t a, int64_t b) {
    int64_t r;
    if (__builtin_add_overflow(a, b, &r)) fail("add overflow");
    return r;
}
static inline __attribute__((unused)) int64_t sub(int64_t a, int64_t b) {
    int64_t r;
    if (__builtin_sub_overflow(a, b, &r)) fail("sub overflow");
    return r;
}
static inline __attribute__((unused)) int64_t mul(int64_t a, int64_t b) {
    int64_t r;
    if (__builtin_mul_overflow(a, b, &r)) fail("mul overflow");
    return r;
}
static inline __attribute__((unused)) int64_t rem(int64_t a, int64_t b) {
    if (b == 0 || (a == INT64_MIN && b == -1)) fail("remainder");
    return a % b;
}
#define CHECK(condition) do { if (!(condition)) fail(#condition); } while (0)
#else
#define add(a, b) ((a) + (b))
#define sub(a, b) ((a) - (b))
#define mul(a, b) ((a) * (b))
#define rem(a, b) ((a) % (b))
#define CHECK(condition) ((void)0)
#endif

static inline __attribute__((unused)) void *allocated(void *pointer) {
    if (pointer == NULL) fail("out of memory");
    return pointer;
}
