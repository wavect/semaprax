/* A vector in a field of a row rests as the bare payload of a nested row. */
static __attribute__((unused)) void spx_leaf_field_store(
    struct spx_context *c, spx_vec_v1 *s, const spx_leaf_layout_v1 *d, uint32_t k, unsigned char *row
) {
    struct spx_vec_authority_entry *e = spx_vec_require_valid(c, s, d->kinds[k] - 16);
    spx_leaf_row_v1 value = { .ptr = s->ptr, .len = s->len, .capacity = s->capacity };
    *e = (struct spx_vec_authority_entry){0}; *s = (spx_vec_v1){0};
    memcpy(row + d->offsets[k], &value, sizeof(value));
}
/* Runs behind a completed copy: every vector of it regains its authority, or
   the whole copy is dropped and the failure of the allocation is reported. */
static __attribute__((unused)) spx_status_token spx_leaf_fields_room(
    struct spx_context *c, const spx_leaf_layout_v1 *d, unsigned char *row
) {
    uint32_t needed = 0;
    for (uint32_t k = 0; k < d->count; ++k) if (d->kinds[k] > 16) ++needed;
    for (uint32_t i = 0; needed && i < SPX_VEC_AUTHORITY_CAPACITY; ++i)
        if (!c->vec_authority[i].live) --needed;
    if (!needed) return SPX_STATUS_SUCCESS;
    spx_status_token failure = spx_vec_failure(c, 3);
    spx_leaf_drop_row(row, d);
    return failure;
}
static __attribute__((unused)) void spx_leaf_field_load(
    struct spx_context *c, const unsigned char *row, const spx_leaf_layout_v1 *d, uint32_t k, spx_vec_v1 *r
) {
    spx_leaf_row_v1 value; memcpy(&value, row + d->offsets[k], sizeof(value));
    uint32_t tag = d->kinds[k] - 16;
    uint64_t generation = spx_vec_next_generation(c);
    uint32_t authority = spx_vec_register(c, value.ptr, value.capacity, generation, tag);
    if (!authority) spx_runtime_invariant_failure("Vec field moved without preflight");
    c->vec_authority[authority - 1].len = value.len;
    *r = (spx_vec_v1){ .ptr = value.ptr, .len = value.len, .capacity = value.capacity,
        .generation = generation, .type_tag = tag, .authority = authority };
    (void)spx_vec_require_valid(c, r, tag);
}
