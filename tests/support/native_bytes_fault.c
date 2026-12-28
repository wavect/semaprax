/* Included before generated C. Refuse only the nonempty Bytes payload with
 * this fixture's independently known length. Leave the production handling intact. */
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#if defined(__unix__) || defined(__APPLE__)
#include <sys/resource.h>
#endif

static bool probe_refuse_output_bytes;
static size_t probe_calloc_attempts;
static size_t probe_output_bytes_attempts;

static void probe_disable_core_dump(void) {
#if defined(__unix__) || defined(__APPLE__)
    const struct rlimit limit = {0, 0};
    assert(setrlimit(RLIMIT_CORE, &limit) == 0);
#endif
}

static void *probe_output_calloc(size_t count, size_t width) {
    ++probe_calloc_attempts;
    if (count == PROBE_OUTPUT_BYTES && width == sizeof(uint8_t)) {
        ++probe_output_bytes_attempts;
        if (probe_refuse_output_bytes) {
            fputs("refused exact output Bytes request\n", stderr);
            return NULL;
        }
    }
#ifdef PROBE_TRACK_ALLOCATIONS
    if (width && count > SIZE_MAX / width) return NULL;
    const size_t bytes = count * width;
    void *owner = malloc(bytes);
    if (owner != NULL) memset(owner, 0, bytes);
    return owner;
#else
    return calloc(count, width);
#endif
}
#define calloc probe_output_calloc
