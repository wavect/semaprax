/* Checked runs reuse every v1 admission, charge, and wire rule. Only the run
   callback is interposed, so a confirmed expiry is never recorded as a sticky
   status. An admitted v1 wire has at least a header: empty Bytes is unambiguous. */
struct spx_process_checked_call_v1 {
    const struct spx_process_callbacks_v1 *callbacks;
    bool expired;
};
static uint32_t spx_process_checked_callback_v1(
    void *opaque, uint64_t tool, spx_slice_u8_v1 argv, uint64_t argv_length,
    spx_slice_u8_v1 input, uint64_t input_length, uint64_t timeout_ms,
    uint64_t stdout_max, uint64_t stderr_max,
    uint8_t *destination, uint64_t capacity, uint64_t *written
) {
    struct spx_process_checked_call_v1 *call = (struct spx_process_checked_call_v1 *)opaque;
    const struct spx_process_callbacks_v1 *callbacks = call->callbacks;
    uint32_t code = callbacks->run(callbacks->context, tool, argv, argv_length,
        input, input_length, timeout_ms, stdout_max, stderr_max,
        destination, capacity, written);
    if (code != 4) return code;
    /* Without a settlement callback, termination cannot be confirmed. */
    if (callbacks->settle == NULL) return code;
    uint32_t settled = callbacks->settle(callbacks->context);
    if (settled != 0 && settled != 7)
        spx_runtime_invariant_failure("process settlement status outside closed table");
    if (settled != 0) return code;
    /* Replace any partial output with an internal empty-output wire. The
       checked helper below discards it before source can observe it. */
    memset(destination, 0, (size_t)capacity);
    destination[0] = 1;
    *written = SPX_PROCESS_HEADER_BYTES_V1;
    call->expired = true;
    return 0;
}
static __attribute__((unused)) spx_status_token spx_host_process_run_checked_v1(
    struct spx_context *ctx, uint64_t tool, spx_slice_u8_v1 argv, uint64_t argv_length,
    spx_slice_u8_v1 input, uint64_t input_length, uint64_t timeout_ms,
    uint64_t stdout_max, uint64_t stderr_max, spx_bytes_v1 *out
) {
    (void)spx_environment_state_v1(ctx);
    struct spx_process_command_state_v1 *state = (struct spx_process_command_state_v1 *)ctx->target_state;
    const struct spx_process_callbacks_v1 *callbacks = state->callbacks;
    struct spx_process_checked_call_v1 call = { .callbacks = callbacks, .expired = false };
    const struct spx_process_callbacks_v1 interposed = {
        .context = &call, .run = spx_process_checked_callback_v1, .settle = NULL
    };
    if (callbacks != NULL && callbacks->run != NULL) state->callbacks = &interposed;
    spx_status_token status = spx_host_process_run_v1(ctx, tool, argv, argv_length,
        input, input_length, timeout_ms, stdout_max, stderr_max, out);
    state->callbacks = callbacks;
    if (call.expired) {
        if (status != SPX_STATUS_SUCCESS)
            spx_runtime_invariant_failure("settled process expiry was not admitted");
        free(out->ptr);
        *out = (spx_bytes_v1){NULL, 0};
    }
    return status;
}
