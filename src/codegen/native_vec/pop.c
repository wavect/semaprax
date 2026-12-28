/* Takes `count` words off the end: one for a scalar element, the fields of one
   row for a Copy record. A vector with fewer keeps its owner. */
static __attribute__((unused)) spx_status_token spx_vec_pop(
    struct spx_context *spx_ctx, uint32_t tag, spx_vec_v1 *source,
    uint64_t count, spx_vec_v1 *result
) {
    struct spx_vec_authority_entry *entry = spx_vec_require_valid(spx_ctx, source, tag);
    if (tag >= UINT32_C(9) || result == NULL || result == source)
        spx_runtime_invariant_failure("invalid bounded Vec pop");
    if (count > source->len) return spx_vec_failure(spx_ctx, UINT32_C(2));
    source->len -= count;
    source->generation = spx_vec_next_generation(spx_ctx);
    entry->len = source->len; entry->generation = source->generation;
    result->ptr = source->ptr; result->len = source->len; result->capacity = source->capacity;
    result->generation = source->generation; result->authority = source->authority;
    result->type_tag = source->type_tag; *source = (spx_vec_v1){0};
    return SPX_STATUS_SUCCESS;
}
