/* Append to text_search.c after the standard integer, bool, allocation,
 * string and stdio headers. */
static uint64_t oracle(const char *text, uint64_t n, const char *pattern,
                       uint64_t m, uint64_t from) {
    if (from > n || m > n - from) return UINT64_MAX;
    if (m == 0) return from;
    for (uint64_t i = from; i <= n - m; ++i) {
        uint64_t j = 0;
        while (j < m && text[i + j] == pattern[j]) ++j;
        if (j == m) return i;
    }
    return UINT64_MAX;
}

static void check_search(const char *text, uint64_t n, const char *pattern,
                         uint64_t m, uint64_t from) {
    uint64_t got = spx_text_search_v1(text, n, pattern, m, from);
    uint64_t expected = oracle(text, n, pattern, m, from);
    if (got != expected) {
        fprintf(stderr, "search mismatch n=%llu m=%llu from=%llu\n",
                (unsigned long long)n, (unsigned long long)m,
                (unsigned long long)from);
        exit(1);
    }
}

int main(void) {
    check_search(NULL, 0, NULL, 0, 0);
    check_search(NULL, 0, NULL, 0, 1);
    char text[256], pattern[24];
    for (unsigned i = 0; i < 256; ++i) text[i] = (char)i;
    for (unsigned byte = 0; byte < 256; ++byte) {
        pattern[0] = (char)byte;
        for (uint64_t from = 0; from <= 257; ++from)
            check_search(text, 256, pattern, 1, from);
    }
    for (unsigned i = 0; i < 256; ++i) text[i] = (char)(i % 3 ? 0x80 : 0);
    for (unsigned i = 0; i < sizeof(pattern); ++i) pattern[i] = (char)(i % 3 ? 0x80 : 0);
    for (uint64_t length = 0; length <= sizeof(pattern); ++length) {
        for (uint64_t from = 0; from <= 257; ++from)
            check_search(text, 256, pattern, length, from);
        if (length) {
            pattern[length - 1] = (char)0xff;
            check_search(text, 256, pattern, length, 0);
            pattern[length - 1] = (char)((length - 1) % 3 ? 0x80 : 0);
        }
    }
    return 0;
}
