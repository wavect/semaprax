/* For validated UTF-8, each byte except 10xxxxxx starts one scalar.
 * Load only complete words. memcpy allows unaligned and aliased spans.
 * Each byte contributes one bit to its own lane, irrespective of byte order.
 * The high byte of the unsigned product sums all eight lanes (at most 8). */
static uint64_t spx_utf8_count_v1(const char *data, uint64_t length) {
    const uint64_t ones = UINT64_C(0x0101010101010101);
    uint64_t extra = 0, offset = 0;
    for (; length - offset >= 8; offset += 8) {
        uint64_t word;
        memcpy(&word, data + offset, sizeof word);
        uint64_t continuation = (word >> 7) & ~(word >> 6) & ones;
        extra += (continuation * ones) >> 56;
    }
    for (; offset < length; ++offset)
        extra += ((uint8_t)data[offset] & UINT8_C(0xc0)) == UINT8_C(0x80);
    return length - extra;
}
