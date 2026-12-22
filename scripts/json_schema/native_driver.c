/* Compile with -DSPX_ENTRY_C='"/absolute/path/entry.c"'. Private ABI. */
#define SPX_NO_ENTRY_WRAPPER
#include SPX_ENTRY_C
#include <stdio.h>

#define MAX_DOCS 32
#ifdef SPX_RUNTIME_PLAN
#define MAX_INPUT (2 + 65535 + 6 + MAX_DOCS * (4 + 4096))
#else
#define MAX_INPUT (6 + MAX_DOCS * (4 + 4096))
#endif
#define MAX_OUTPUT (6 + MAX_DOCS * (1 + 65 * 8))

static int process(unsigned char *input, size_t n, unsigned char *output, size_t *written) {
    size_t p = 0, out = 6;
#ifdef SPX_RUNTIME_PLAN
    if (ferror(stdin) || n < 2 || n > MAX_INPUT) return 1;
    size_t plan_len = ((size_t)input[0] << 8) | input[1];
    p = 2;
    if (plan_len < 2 || n - p < plan_len) return 1;
    size_t end = ((size_t)input[p] << 8) | input[p + 1];
    if (end < 2 || end > plan_len || (end - 2) % 8 != 0) return 1;
    spx_slice_u8_v1 plan = {input + p, plan_len};
    p += plan_len;
#endif
    size_t wire = p;
    if (n - p < 6) return 1;
    p += 6;
    if (ferror(stdin) || n > MAX_INPUT ||
        memcmp(input + wire, "SPXD\1", 5) != 0 || input[wire + 5] < 1 || input[wire + 5] > MAX_DOCS)
        return 1;
    memcpy(output, input + wire, 6);
    for (unsigned int d = 0; d < input[wire + 5]; ++d) {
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
#ifdef SPX_RUNTIME_PLAN
            if (spx_decl_736368656d612e72756e74696d652e646961676e6f7365(&ctx, plan, slice, i, &word) != SPX_STATUS_SUCCESS || word < 0) return 1;
#else
            if (spx_decl_736368656d612e67656e6572617465642e646961676e6f7365(&ctx, slice, i, &word) != SPX_STATUS_SUCCESS || word < 0) return 1;
#endif
            uint64_t value = (uint64_t)word;
            for (int shift = 56; shift >= 0; shift -= 8) output[out++] = (unsigned char)(value >> shift);
            ++count;
            if (word == 0) break;
        }
        output[count_at] = (unsigned char)count;
    }
    if (p != n) return 1;
    *written = out;
    return 0;
}

int main(int argc, char **argv) {
    unsigned char input[MAX_INPUT + 1], output[MAX_OUTPUT];
    size_t written;
#ifdef SPX_RUNTIME_PLAN
    if (argc == 2 && strcmp(argv[1], "--identity") == 0)
        return puts(SPX_RUNTIME_IDENTITY) < 0 ? 1 : 0;
    if (argc == 2 && strcmp(argv[1], "--stream") == 0) {
        unsigned int exchanges = 0;
        for (;;) {
            unsigned char header[4];
            size_t got = fread(header, 1, 4, stdin);
            if (got == 0 && feof(stdin)) return 0;
            if (got != 4 || ++exchanges > 1032) return 1;
            uint32_t len = ((uint32_t)header[0] << 24) | ((uint32_t)header[1] << 16) |
                           ((uint32_t)header[2] << 8) | header[3];
            if (len < 8 || len > MAX_INPUT || fread(input, 1, len, stdin) != len) return 1;
            if (process(input, len, output, &written)) return 1;
            header[0] = (unsigned char)(written >> 24);
            header[1] = (unsigned char)(written >> 16);
            header[2] = (unsigned char)(written >> 8);
            header[3] = (unsigned char)written;
            if (fwrite(header, 1, 4, stdout) != 4 || fwrite(output, 1, written, stdout) != written || fflush(stdout)) return 1;
        }
    }
#endif
    (void)argc; (void)argv;
    size_t n = fread(input, 1, sizeof(input), stdin);
    if (process(input, n, output, &written)) return 1;
    return fwrite(output, 1, written, stdout) == written && fflush(stdout) == 0 ? 0 : 1;
}
