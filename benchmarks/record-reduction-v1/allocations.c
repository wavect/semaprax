/* Counts the heap requests of one native process (macOS or glibc Linux).
 * Preloaded for untimed runs only. At exit it writes "<requests> <bytes>" to
 * the file named by SPX_COUNT_FILE. */
#include <fcntl.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

static atomic_ullong requests, bytes;

static void note(size_t size) {
    atomic_fetch_add(&requests, 1);
    atomic_fetch_add(&bytes, size);
}

#ifdef __APPLE__
static void *counted_malloc(size_t size) { note(size); return malloc(size); }
static void *counted_calloc(size_t count, size_t size) { note(count * size); return calloc(count, size); }
static void *counted_realloc(void *old, size_t size) { note(size); return realloc(old, size); }

__attribute__((used, section("__DATA,__interpose")))
static const struct { const void *replacement, *original; } interposed[] = {
    {(const void *)counted_malloc, (const void *)malloc},
    {(const void *)counted_calloc, (const void *)calloc},
    {(const void *)counted_realloc, (const void *)realloc},
};
#else
extern void *__libc_malloc(size_t);
extern void *__libc_calloc(size_t, size_t);
extern void *__libc_realloc(void *, size_t);
void *malloc(size_t size) { note(size); return __libc_malloc(size); }
void *calloc(size_t count, size_t size) { note(count * size); return __libc_calloc(count, size); }
void *realloc(void *old, size_t size) { note(size); return __libc_realloc(old, size); }
#endif

__attribute__((destructor)) static void report(void) {
    unsigned long long seen = atomic_load(&requests), size = atomic_load(&bytes);
    const char *path = getenv("SPX_COUNT_FILE");
    char line[64];
    if (path == NULL) return;
    int length = snprintf(line, sizeof line, "%llu %llu\n", seen, size);
    int file = open(path, O_WRONLY | O_CREAT | O_EXCL, 0600);
    if (file < 0) return;
    if (write(file, line, (size_t)length) != length) unlink(path);
    close(file);
}
