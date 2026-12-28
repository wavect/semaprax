/* Ends the payload of a vector in a field of a row. That of kind 25 lies in the
   storage of a leaf Vec, whose header names the layout of the texts in it. */
static __attribute__((unused)) void spx_leaf_drop_storage(spx_vec_v1 *s);
static __attribute__((unused)) void spx_leaf_payload_drop(uint32_t kind, spx_leaf_row_v1 value) {
    if (kind != 25) { free(value.ptr); return; }
    spx_vec_v1 rows = { .ptr = value.ptr, .len = value.len, .capacity = value.capacity };
    spx_leaf_drop_storage(&rows);
}
/* Replaces such a payload by a copy of the same length and capacity. Its rows
   hold scalars and texts only. A failure keeps nothing of the copy. */
static __attribute__((unused)) bool spx_leaf_rows_copy(spx_leaf_row_v1 *row) {
    const spx_leaf_layout_v1 *d = spx_leaf_storage((unsigned char *)(void *)row->ptr)->layout;
    spx_leaf_layout_check(d);
    if (d->tag != 12 || row->len > row->capacity || row->capacity > d->capacity)
        spx_runtime_invariant_failure("invalid owned leaf Vec in a row");
    spx_leaf_storage_v1 *copy = calloc(1, offsetof(spx_leaf_storage_v1, data) + (size_t)row->capacity * d->stride);
    if (!copy) return false;
    copy->layout = d;
    for (uint64_t i = 0; i < row->len; ++i) {
        const unsigned char *from = (const unsigned char *)(const void *)row->ptr + i * d->stride;
        unsigned char *to = copy->data + i * d->stride;
        for (uint32_t k = 0; k < d->count; ++k) {
            if (d->kinds[k] > 9) spx_runtime_invariant_failure("nested owner in the Vec of a row");
            if (d->kinds[k] < 9) { memcpy(to + d->offsets[k], from + d->offsets[k], 8); continue; }
            char *text; memcpy(&text, from + d->offsets[k], sizeof(text));
            uint64_t length = spx_string_length_v10(text);
            struct spx_string_v10 *made = length > (uint64_t)SIZE_MAX - offsetof(struct spx_string_v10, data) - 1
                ? NULL : malloc(offsetof(struct spx_string_v10, data) + (size_t)length + 1);
            if (!made) {
                while (k != 0) {
                    if (d->kinds[--k] != 9) continue;
                    memcpy(&text, to + d->offsets[k], sizeof(text)); spx_string_drop(text);
                }
                while (i != 0) spx_leaf_drop_row(copy->data + --i * d->stride, d);
                free(copy);
                return false;
            }
            made->len = length;
            if (length) memcpy(made->data, text, (size_t)length);
            made->data[length] = '\0'; text = made->data;
            memcpy(to + d->offsets[k], &text, sizeof(text));
        }
    }
    row->ptr = (spx_bytes_v1 *)(void *)copy->data;
    return true;
}
