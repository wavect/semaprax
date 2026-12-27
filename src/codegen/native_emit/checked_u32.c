static __attribute__((unused)) spx_status_token spx_rt_u32_add(
    struct spx_context *spx_ctx, uint32_t a, uint32_t b, uint32_t *result_out
) {
    if (b > UINT32_MAX - a) {
        return spx_rt_arithmetic_failure(
            spx_ctx, SPX_STATUS_ARITHMETIC_ADD_OVERFLOW, "addition overflow"
        );
    }
    *result_out = a + b;
    return SPX_STATUS_SUCCESS;
}
