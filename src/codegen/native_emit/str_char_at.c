/* Checked decode of the Unicode scalar that starts at `offset`. It reads at
 * most four bytes, so a loop over the text stays linear. */
static __attribute__((unused)) bool spx_str_char_at_v1(spx_str_v1 value, uint64_t offset, uint32_t *out) {
    if (value.len != UINT64_C(0) && value.data == NULL)
        spx_runtime_invariant_failure("borrowed str has null data with nonzero length");
    if (offset >= value.len) return false;
    const uint8_t *bytes = value.data + (size_t)offset;
    const uint8_t first = bytes[0];
    if ((first & UINT8_C(0xc0)) == UINT8_C(0x80)) return false;
    if (first < UINT8_C(0x80)) {
        *out = (uint32_t)first;
        return true;
    }
    const uint64_t width = first < UINT8_C(0xe0) ? UINT64_C(2)
        : first < UINT8_C(0xf0) ? UINT64_C(3) : UINT64_C(4);
    if (width > value.len - offset)
        spx_runtime_invariant_failure("borrowed str has truncated UTF-8");
    uint32_t scalar = (uint32_t)first & (UINT32_C(0x7f) >> (unsigned)width);
    for (uint64_t tail = UINT64_C(1); tail < width; ++tail) {
        if ((bytes[tail] & UINT8_C(0xc0)) != UINT8_C(0x80))
            spx_runtime_invariant_failure("borrowed str is not canonical UTF-8");
        scalar = (scalar << 6) | ((uint32_t)bytes[tail] & UINT32_C(0x3f));
    }
    const uint32_t minimum = width == UINT64_C(2) ? UINT32_C(0x80)
        : width == UINT64_C(3) ? UINT32_C(0x800) : UINT32_C(0x10000);
    if (scalar < minimum || scalar > UINT32_C(0x10ffff)
        || (scalar >= UINT32_C(0xd800) && scalar <= UINT32_C(0xdfff)))
        spx_runtime_invariant_failure("borrowed str is not canonical UTF-8");
    *out = scalar;
    return true;
}
