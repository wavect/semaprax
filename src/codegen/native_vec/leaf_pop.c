/* Drops the last row with everything it owns. */
static __attribute__((unused)) spx_status_token spx_leaf_pop(
    struct spx_context *c, spx_vec_v1 *s, const spx_leaf_layout_v1 *d, spx_vec_v1 *r
) {
    struct spx_vec_authority_entry *e = spx_leaf_check(c, s, d);
    if (!r || r == s) spx_runtime_invariant_failure("invalid owned leaf Vec pop");
    if (s->len == 0) return spx_vec_failure(c, 2);
    --s->len;
    spx_leaf_drop_row((unsigned char *)(void *)s->ptr + s->len * d->stride, d);
    spx_vec_transfer_result(c, s, e, r);
    return SPX_STATUS_SUCCESS;
}
