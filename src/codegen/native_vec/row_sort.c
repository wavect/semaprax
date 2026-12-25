#ifndef SPX_VEC_ROW_SORT_V1
#define SPX_VEC_ROW_SORT_V1
/* A stable sort of rows of at most 128 bytes, merged from sorted runs. Without
   memory for a copy of the rows it inserts each into the sorted ones before
   it, so a sort has no failure of its own. */
typedef int (*spx_vec_row_order_v1)(const void *context, const unsigned char *a, const unsigned char *b);
static __attribute__((unused)) void spx_vec_insert_rows_v1(
    unsigned char *rows, uint64_t count, size_t stride, const void *context, spx_vec_row_order_v1 order
) {
    for (uint64_t i = 1; i < count; ++i) {
        unsigned char row[128]; memcpy(row, rows + i * stride, stride);
        uint64_t low = 0, high = i;
        while (low < high) {
            uint64_t middle = low + (high - low) / 2;
            if (order(context, rows + middle * stride, row) > 0) high = middle;
            else low = middle + 1;
        }
        memmove(rows + (low + 1) * stride, rows + low * stride, (size_t)(i - low) * stride);
        memcpy(rows + low * stride, row, stride);
    }
}
static __attribute__((unused)) void spx_vec_sort_rows_v1(
    unsigned char *rows, uint64_t count, size_t stride, const void *context, spx_vec_row_order_v1 order
) {
    const uint64_t run = 32;
    if (!stride || stride > 128) spx_runtime_invariant_failure("invalid Vec row stride");
    unsigned char *copy = count > run ? malloc((size_t)count * stride) : NULL;
    if (!copy) { spx_vec_insert_rows_v1(rows, count, stride, context, order); return; }
    for (uint64_t start = 0; start < count; start += run)
        spx_vec_insert_rows_v1(rows + start * stride, count - start < run ? count - start : run, stride, context, order);
    unsigned char *from = rows, *to = copy;
    for (uint64_t width = run; width < count; width *= 2) {
        for (uint64_t start = 0; start < count; start += 2 * width) {
            uint64_t middle = count - start < width ? count : start + width;
            uint64_t end = count - middle < width ? count : middle + width;
            uint64_t a = start, b = middle;
            for (uint64_t k = start; k < end; ++k) {
                bool left = a < middle && (b == end || order(context, from + a * stride, from + b * stride) <= 0);
                memcpy(to + k * stride, from + (left ? a : b) * stride, stride);
                if (left) ++a; else ++b;
            }
        }
        unsigned char *next = from; from = to; to = next;
    }
    if (from != rows) memcpy(rows, from, (size_t)count * stride);
    free(copy);
}
#endif
