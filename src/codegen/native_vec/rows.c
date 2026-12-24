/* Moves a live scalar Vec into outer storage and retires its authority. */
static __attribute__((unused)) void spx_leaf_row_store(
    struct spx_context *c, spx_vec_v1 *s, const spx_leaf_layout_v1 *d, unsigned char *out
) {
    struct spx_vec_authority_entry *e = spx_vec_require_valid(c, s, d->kinds[0] - 16);
    spx_leaf_row_v1 row = { .ptr = s->ptr, .len = s->len, .capacity = s->capacity };
    *e = (struct spx_vec_authority_entry){0}; *s = (spx_vec_v1){0};
    memcpy(out, &row, sizeof(row));
}
/* Runs before the iterator moves a row, while every owner is still live. */
static __attribute__((unused)) spx_status_token spx_leaf_row_room(struct spx_context *c, bool needed) {
    if (!needed) return SPX_STATUS_SUCCESS;
    for (uint32_t i = 0; i < SPX_VEC_AUTHORITY_CAPACITY; ++i)
        if (!c->vec_authority[i].live) return SPX_STATUS_SUCCESS;
    return spx_vec_failure(c, 3);
}
static __attribute__((unused)) void spx_leaf_row_load(
    struct spx_context *c, const unsigned char *from, const spx_leaf_layout_v1 *d, spx_vec_v1 *r
) {
    spx_leaf_row_v1 row; memcpy(&row, from, sizeof(row));
    uint32_t tag = d->kinds[0] - 16;
    uint64_t generation = spx_vec_next_generation(c);
    uint32_t authority = spx_vec_register(c, row.ptr, row.capacity, generation, tag);
    if (!authority) spx_runtime_invariant_failure("nested Vec row moved without preflight");
    c->vec_authority[authority - 1].len = row.len;
    *r = (spx_vec_v1){ .ptr = row.ptr, .len = row.len, .capacity = row.capacity,
        .generation = generation, .type_tag = tag, .authority = authority };
    (void)spx_vec_require_valid(c, r, tag);
}
static __attribute__((unused)) spx_status_token spx_leaf_row_at(
    struct spx_context *c, const spx_vec_v1 *s, const spx_leaf_layout_v1 *d,
    uint64_t index, spx_leaf_row_v1 *row
) {
    (void)spx_leaf_check(c, s, d);
    if (d->count != 1 || d->kinds[0] <= 16) spx_runtime_invariant_failure("invalid nested Vec layout");
    if (index >= s->len) return spx_vec_failure(c, 2);
    memcpy(row, (const unsigned char *)(const void *)s->ptr + index * d->stride, sizeof(*row));
    return SPX_STATUS_SUCCESS;
}
static __attribute__((unused)) spx_status_token spx_leaf_row_clone(
    struct spx_context *c, const spx_vec_v1 *s, const spx_leaf_layout_v1 *d,
    uint64_t index, spx_vec_v1 *r
) {
    spx_leaf_row_v1 row;
    spx_status_token status = spx_leaf_row_at(c, s, d, index, &row);
    if (status != SPX_STATUS_SUCCESS) return status;
    status = spx_vec_with_capacity(c, d->kinds[0] - 16, row.capacity, r);
    if (status != SPX_STATUS_SUCCESS) return status;
    if (row.len) memcpy(r->ptr, row.ptr, (size_t)row.len * sizeof(uint64_t));
    r->len = row.len; c->vec_authority[r->authority - 1].len = row.len;
    return SPX_STATUS_SUCCESS;
}
static __attribute__((unused)) spx_status_token spx_leaf_row_len(
    struct spx_context *c, const spx_vec_v1 *s, const spx_leaf_layout_v1 *d,
    uint64_t index, uint64_t *out
) {
    spx_leaf_row_v1 row;
    spx_status_token status = spx_leaf_row_at(c, s, d, index, &row);
    if (status == SPX_STATUS_SUCCESS) *out = row.len;
    return status;
}
static __attribute__((unused)) spx_status_token spx_leaf_cell(
    struct spx_context *c, const spx_vec_v1 *s, const spx_leaf_layout_v1 *d,
    uint64_t index, uint64_t column, uint64_t *out
) {
    spx_leaf_row_v1 row;
    spx_status_token status = spx_leaf_row_at(c, s, d, index, &row);
    if (status != SPX_STATUS_SUCCESS) return status;
    if (column >= row.len) return spx_vec_failure(c, 2);
    memcpy(out, (const unsigned char *)(const void *)row.ptr + column * sizeof(*out), sizeof(*out));
    return SPX_STATUS_SUCCESS;
}
