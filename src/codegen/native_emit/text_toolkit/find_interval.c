/* One immutable pair and one loop invocation. Zero means no prior query.
 * The first hit (or miss) is also the answer at every start between the
 * previous start and the hit (or end). No addresses survive an iteration. */
typedef struct { uint64_t start_plus_one; int64_t hit; } spx_find_interval_v1;

static __attribute__((unused)) spx_status_token spx_string_find_interval_v1(
    struct spx_context *ctx, const char *text, uint64_t n, const char *needle,
    uint64_t m, int64_t from, int64_t *out, spx_find_interval_v1 *range
) {
    if (from < 0 || (uint64_t)from > n || m == 0)
        return spx_string_find_v1(ctx, text, n, needle, m, from, out);
    const uint64_t start = (uint64_t)from;
    uint64_t limit = n;
    int64_t fallback = -1;
    if (range->start_plus_one != 0) {
        const uint64_t previous = range->start_plus_one - 1;
        if (start >= previous && (range->hit < 0 || from <= range->hit)) {
            *out = range->hit;
            return SPX_STATUS_SUCCESS;
        }
        if (start < previous) {
            /* Only new starts [start, previous) need testing. Retain m-1
             * bytes past that boundary for a match straddling it. */
            fallback = range->hit;
            if (m - 1 < n - previous) limit = previous + (m - 1);
        }
    }
    const uint64_t found = spx_text_search_v1(text, limit, needle, m, start);
    range->hit = found == UINT64_MAX ? fallback : (int64_t)found;
    range->start_plus_one = start + 1;
    *out = range->hit;
    return SPX_STATUS_SUCCESS;
}
