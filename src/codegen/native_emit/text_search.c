#include <string.h>

/* Two-way byte search for length-delimited String operations. As in the
 * owned str view matcher, split is the maximal suffix position plus one.
 * Neither input needs a terminator. An empty span may have a null address. */
typedef struct { uint64_t split, period; } spx_text_factor_v1;

static spx_text_factor_v1 spx_text_factorize_v1(const uint8_t *p, uint64_t m, bool reverse) {
    uint64_t split = 0, candidate = 0, offset = 1, period = 1;
    while (offset < m - candidate) {
        const uint8_t left = p[split + offset - 1], right = p[candidate + offset];
        if (left == right) {
            if (offset == period) { candidate += period; offset = 1; }
            else ++offset;
        } else if (reverse ? left < right : left > right) {
            candidate += offset;
            offset = 1;
            period = candidate + 1 - split;
        } else {
            split = candidate + 1;
            ++candidate;
            offset = period = 1;
        }
    }
    return (spx_text_factor_v1){split, period};
}

static uint64_t spx_text_two_way_v1(
    const char *text, uint64_t n, const char *pattern, uint64_t m, uint64_t from
) {
    const uint8_t *p = (const uint8_t *)pattern;
    const spx_text_factor_v1 a = spx_text_factorize_v1(p, m, false);
    const spx_text_factor_v1 b = spx_text_factorize_v1(p, m, true);
    const spx_text_factor_v1 factor = a.split > b.split ? a : b;
    const uint64_t split = factor.split;
    uint64_t period = factor.period, retained = 0;
    /* A periodic shift preserves an already matched prefix. Otherwise a
     * full right match permits a long shift without reusing any bytes. */
    if (period <= m && split <= m - period && memcmp(p, p + period, (size_t)split) == 0) {
        retained = m - period;
    } else {
        const uint64_t left = split == 0 ? 0 : split - 1, right = m - split;
        period = (left > right ? left : right) + 1;
    }
    const uint64_t last = n - m;
    uint64_t memory = 0;
    for (;;) {
        uint64_t i = split > memory ? split : memory;
        while (i < m && pattern[i] == text[from + i]) ++i;
        if (i < m) {
            const uint64_t advance = i - split + 1;
            if (advance > last - from) return UINT64_MAX;
            from += advance;
            memory = 0;
        } else {
            i = split;
            while (i > memory && pattern[i - 1] == text[from + i - 1]) --i;
            if (i <= memory) return from;
            if (period > last - from) return UINT64_MAX;
            from += period;
            memory = retained;
        }
    }
}

static uint64_t spx_text_search_v1(
    const char *text, uint64_t n, const char *pattern, uint64_t m, uint64_t from
) {
    if (from > n || m > n - from) return UINT64_MAX;
    if (m == 0) return from;
    if (m == 1) {
        const char *found = memchr(text + from, (unsigned char)pattern[0], (size_t)(n - from));
        return found == NULL ? UINT64_MAX : (uint64_t)(found - text);
    }
    const uint64_t last = n - m;
    /* A fixed amount of work per start, including for repeated prefixes.
     * Two possibly overlapping four-byte ranges cover lengths 4 through 8.
     * Constant-size memcmp allows unaligned spans without reading past them. */
    if (m <= 3) {
        for (; from <= last; ++from) {
            if (text[from] == pattern[0] && text[from + m - 1] == pattern[m - 1] &&
                (m < 3 || text[from + 1] == pattern[1])) return from;
        }
        return UINT64_MAX;
    }
    if (m <= 8) {
        for (; from <= last; ++from) {
            if (memcmp(text + from, pattern, 4) == 0 &&
                memcmp(text + from + (m - 4), pattern + (m - 4), 4) == 0) return from;
        }
        return UINT64_MAX;
    }
    /* Spend at most one full comparison before factoring a long needle.
     * After a miss, the very next byte may start an overlapping match. */
    if (text[from] == pattern[0] && text[from + m - 1] == pattern[m - 1] &&
        memcmp(text + from, pattern, (size_t)m) == 0) return from;
    if (from == last) return UINT64_MAX;
    return spx_text_two_way_v1(text, n, pattern, m, from + 1);
}
