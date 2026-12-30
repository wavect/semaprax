/* Appended to generated C: independent byte-search oracle for interval reuse. */
static int64_t naive_find(const char *text, size_t n, const char *needle, size_t m, size_t from) {
    for (size_t i = from; i <= n && m <= n - i; ++i) {
        size_t j = 0;
        while (j < m && text[i + j] == needle[j]) ++j;
        if (j == m) return (int64_t)i;
    }
    return -1;
}

static unsigned random_state = 0x9e3779b9u;
static unsigned random_word(void) {
    random_state ^= random_state << 13;
    random_state ^= random_state >> 17;
    random_state ^= random_state << 5;
    return random_state;
}

static size_t comparisons;

static int check_pair(const char *text, size_t n, const char *needle, size_t m) {
    struct spx_status_entry entries[8];
    struct spx_context ctx = {0};
    spx_find_interval_v1 range = {0};
    if (!spx_context_init(&ctx, 19, entries, 8, NULL, NULL, NULL)) return 1;
    for (size_t i = 0; i < (n + 1) * 3; ++i) {
        size_t from = i <= n ? n - i : i <= 2 * n + 1 ? i - n - 1 : random_word() % (n + 1);
        int64_t out = INT64_MIN;
        if (spx_string_find_interval_v1(&ctx, text, n, needle, m, (int64_t)from, &out, &range) != SPX_STATUS_SUCCESS ||
            out != naive_find(text, n, needle, m, from)) return 2;
        ++comparisons;
    }
    for (int pass = 0; pass < 2; ++pass) {
        int64_t out = INT64_MIN;
        size_t seed = pass ? n : 0;
        if (spx_string_find_interval_v1(&ctx, text, n, needle, m, (int64_t)seed, &out, &range) != SPX_STATUS_SUCCESS ||
            out != naive_find(text, n, needle, m, seed)) return 3;
        ++comparisons;
        const spx_find_interval_v1 prior = range;
        out = INT64_MIN;
        int64_t from = pass ? (int64_t)n + 1 : -1;
        spx_status_token token = spx_string_find_interval_v1(&ctx, text, n, needle, m, from, &out, &range);
        const struct spx_normalized_status *status = spx_status_resolve(&ctx, token);
        if (!status || strcmp(status->domain_id, "semaprax.text.v1") != 0 || status->code != 1 || out != INT64_MIN ||
            prior.start_plus_one != range.start_plus_one || prior.hit != range.hit) return 3;
    }
    return 0;
}

int main(void) {
    char text[96], needle[24];
    for (unsigned trial = 0; trial < 400; ++trial) {
        size_t n = random_word() % (sizeof(text) + 1), m = random_word() % (sizeof(needle) + 1);
        for (size_t i = 0; i < n; ++i) text[i] = (char)(random_word() & 3 ? random_word() & 0xff : 0);
        for (size_t i = 0; i < m; ++i) needle[i] = (char)(random_word() & 0xff);
        if (m <= n && (trial & 1)) memcpy(needle, text + random_word() % (n - m + 1), m);
        if (check_pair(text, n, needle, m)) return 1;
    }
    if (check_pair("ababababababababab", 18, "babababab", 9)) return 2;
    if (check_pair("aaaaaaaaaaaa", 12, "aaaaab", 6)) return 3;
    if (check_pair("a\0\xff\0a\0\xff", 7, "\0\xff", 2)) return 4;
    if (check_pair("abc", 3, "", 0)) return 5;
    if (check_pair("", 0, "x", 1)) return 6;
    printf("%zu comparisons\n", comparisons);
    return 0;
}
