// Append to the frame.payload provider in place of handle_identity.c.
// Keep the provider calls opaque even when compiled in the same translation unit.
#include <inttypes.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>

static spx_owned_data_status_v1 (*volatile initialize)(void *, uint64_t) =
    spx_owned_data_context_init_v1;
static spx_owned_data_status_v1 (*volatile payload)(spx_context_v1 *, const uint8_t *,
    uint64_t, uint32_t *, spx_owned_bytes_handle_v1 *, int64_t *) =
    spx_owned_data_call_spx_frame_dot_payload_v1;
static spx_owned_data_status_v1 (*volatile copy_bytes)(spx_context_v1 *,
    spx_owned_bytes_handle_v1, uint8_t *, uint64_t) = spx_owned_bytes_copy_v1;
static spx_owned_data_status_v1 (*volatile release_bytes)(spx_context_v1 *,
    spx_owned_bytes_handle_v1) = spx_owned_bytes_drop_v1;
static spx_owned_data_status_v1 (*volatile close_context)(spx_context_v1 *) =
    spx_owned_data_context_drop_v1;

static uint64_t now_ns(void) {
    struct timespec time;
#ifdef CLOCK_MONOTONIC
    if (clock_gettime(CLOCK_MONOTONIC, &time) != 0) return 0;
#else
    if (timespec_get(&time, TIME_UTC) != TIME_UTC) return 0;
#endif
    return (uint64_t)time.tv_sec * UINT64_C(1000000000) + (uint64_t)time.tv_nsec;
}

int main(void) {
    const uint64_t iterations = UINT64_C(50000);
    const uint64_t size = spx_owned_data_context_size_v1();
    if (size != sizeof(spx_context_v1)) return 1;
    spx_context_v1 *context = malloc((size_t)size);
    if (context == NULL) return 2;

    uint64_t checksum = 0;
    uint64_t start = now_ns();
    if (start == 0) return 3;
    for (uint64_t i = 0; i < iterations; ++i) {
        uint8_t input = (uint8_t)i;
        uint8_t output = (uint8_t)~input;
        uint32_t tag = UINT32_MAX;
        spx_owned_bytes_handle_v1 handle = 0;
        int64_t error = INT64_MAX;
        if (initialize(context, size) != SPX_OWNED_DATA_SUCCESS) return 4;
        if (payload(context, &input, 1, &tag, &handle, &error) != SPX_OWNED_DATA_SUCCESS
            || tag != 0 || handle == 0 || error != 0) return 5;
        if (copy_bytes(context, handle, &output, 1) != SPX_OWNED_DATA_SUCCESS
            || output != input) return 6;
        checksum += output;
        if (release_bytes(context, handle) != SPX_OWNED_DATA_SUCCESS) return 7;
        if (close_context(context) != SPX_OWNED_DATA_SUCCESS) return 8;
    }
    uint64_t end = now_ns();
    free(context);
    if (end <= start) return 9;
    printf("{\"iterations\":%" PRIu64 ",\"checksum\":%" PRIu64
           ",\"elapsed_ns\":%" PRIu64 ",\"context_bytes\":%" PRIu64
           ",\"header_bytes\":%zu}\n",
           iterations, checksum, end - start, size, offsetof(spx_context_v1, slots));
    return 0;
}
