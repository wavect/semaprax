/* Compile with -DSPX_ENTRY_C='"/absolute/path/entry.c"'. Private ABI. */
#define SPX_NO_ENTRY_WRAPPER
#include SPX_ENTRY_C
#include <stdio.h>

#define MAX_DOCS 32
#define MAX_INPUT (6 + MAX_DOCS * (4 + 4096))
#define MAX_OUTPUT (6 + MAX_DOCS * (1 + 65 * 8))

int main(void) {
    unsigned char input[MAX_INPUT + 1], output[MAX_OUTPUT];
    size_t n = fread(input, 1, sizeof(input), stdin), p = 6, out = 6;
    if (ferror(stdin) || n < 6 || n > MAX_INPUT ||
        memcmp(input, "SPXD\1", 5) != 0 || input[5] < 1 || input[5] > MAX_DOCS)
        return 1;
    memcpy(output, input, 6);
    for (unsigned int d = 0; d < input[5]; ++d) {
        if (n - p < 4) return 1;
        uint32_t len = ((uint32_t)input[p] << 24) | ((uint32_t)input[p+1] << 16) |
                       ((uint32_t)input[p+2] << 8) | input[p+3];
        p += 4;
        if (len > 4096 || n - p < len) return 1;
        spx_slice_u8_v1 slice = {len ? input + p : NULL, len};
        p += len;
        size_t count_at = out++;
        unsigned int count = 0;
        for (int64_t i = 0; i <= 64; ++i) {
            struct spx_status_entry entries[1];
            struct spx_context ctx = {0};
            int64_t word = 0;
            if (!spx_context_init(&ctx, UINT64_C(1), entries, UINT32_C(1), NULL, NULL, NULL)) return 1;
            if (spx_decl_736368656d612e67656e6572617465642e646961676e6f7365(&ctx, slice, i, &word) != SPX_STATUS_SUCCESS || word < 0) return 1;
            uint64_t value = (uint64_t)word;
            for (int shift = 56; shift >= 0; shift -= 8) output[out++] = (unsigned char)(value >> shift);
            ++count;
            if (word == 0) break;
        }
        output[count_at] = (unsigned char)count;
    }
    if (p != n) return 1;
    return fwrite(output, 1, out, stdout) == out && fflush(stdout) == 0 ? 0 : 1;
}
