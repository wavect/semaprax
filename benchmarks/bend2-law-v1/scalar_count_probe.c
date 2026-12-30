/* Appended to generated C compiled with SPX_NO_ENTRY_WRAPPER. */
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

static int check(size_t offset, size_t length, int mixed) {
    /* The final input byte is the final allocated byte, including at offset 0. */
    size_t allocation = offset + length;
    unsigned char *storage = malloc(allocation ? allocation : 1);
    if (!storage) return 1;
    char *data = (char *)storage + offset;
    uint64_t expected = 0;
    static const unsigned char scalar[][4] = {
        {'A', 0, 0, 0}, {0, 0, 0, 0}, {0xc3, 0xa9, 0, 0},
        {0xcc, 0x81, 0, 0}, {0xe2, 0x82, 0xac, 0},
        {0xf0, 0x9f, 0x98, 0x80}
    };
    static const size_t widths[] = {1, 1, 2, 2, 3, 4};
    size_t at = 0, index = 0;
    while (at < length) {
        size_t choice = mixed ? index++ % 6 : index++ % 2;
        size_t width = widths[choice];
        if (width > length - at) { choice = 0; width = 1; }
        memcpy(data + at, scalar[choice], width);
        at += width;
        ++expected;
    }
    uint64_t actual = spx_utf8_count_v1(data, (uint64_t)length);
    free(storage);
    return actual == expected ? 0 : 1;
}

/* Stable declaration ID "counts.view" in string_operand_reads.rs. */
int main(int argc, char **argv) {
    (void)argv;
    struct spx_status_entry entries[16];
    struct spx_context ctx = {0};
    if (!spx_context_init(&ctx, 9, entries, 16, NULL, NULL, NULL)) return 5;
    const uint8_t input[] = {'_', 'A', 0, 0xc3, 0xa9, 0xff};
    spx_str_v1 view = {input + 1, argc > 1 ? 5 : 4};
    int64_t result = -1;
    if (spx_decl_636f756e74732e76696577(&ctx, view, &result) != SPX_STATUS_SUCCESS ||
        result != 3 || argc > 1) return 6;
    if (spx_utf8_count_v1(NULL, 0) != 0) return 1;
    /* A, NUL, e-acute, combining acute, euro, and supplementary emoji. */
    static const char known[] = "A\0\xc3\xa9\xcc\x81\xe2\x82\xac\xf0\x9f\x98\x80";
    if (spx_utf8_count_v1(known, sizeof(known) - 1) != 6) return 2;
    static const size_t lengths[] = {
        0, 1, 2, 3, 7, 8, 9, 15, 16, 17, 23, 24, 25,
        31, 32, 33, 39, 40, 41, 63, 64, 65, 95, 96, 97,
        127, 128, 129, 255, 256, 257
    };
    for (size_t offset = 0; offset < 8; ++offset) {
        for (size_t i = 0; i < sizeof(lengths) / sizeof(lengths[0]); ++i) {
            if (check(offset, lengths[i], 0)) return 3;
            if (check(offset, lengths[i], 1)) return 4;
        }
    }
    return 0;
}
