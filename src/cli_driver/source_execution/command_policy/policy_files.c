/* The process of a compiled command with scoped file reads. It asks for each
   read on stdout and takes the answer from stdin; it never opens a path. */
static void spx_policy_files_put_v1(uint8_t *bytes, uint32_t value) {
    for (uint32_t index = UINT32_C(0); index < UINT32_C(4); ++index)
        bytes[index] = (uint8_t)((value >> (index * UINT32_C(8))) & UINT32_C(255));
}

static uint32_t spx_policy_files_word_v1(const uint8_t *bytes) {
    return (uint32_t)bytes[0] | ((uint32_t)bytes[1] << 8) |
        ((uint32_t)bytes[2] << 16) | ((uint32_t)bytes[3] << 24);
}

static bool spx_policy_files_send_v1(const uint8_t *bytes, size_t length) {
    return length == 0u || fwrite(bytes, 1u, length, stdout) == length;
}

static bool spx_policy_files_receive_v1(uint8_t *bytes, size_t length) {
    return length == 0u || fread(bytes, 1u, length, stdin) == length;
}

static uint32_t spx_policy_files_read_v1(
    void *context, spx_slice_u8_v1 path, uint64_t path_length,
    uint8_t *destination, uint64_t capacity, uint64_t *written_out
) {
    bool *live = (bool *)context;
    uint8_t request[9] = { UINT8_C(1) };
    uint8_t answer[8];
    if (!*live) return SPX_FILESYSTEM_IO_FAILURE_V1;
    *live = false;
    spx_policy_files_put_v1(request + 1, (uint32_t)path_length);
    spx_policy_files_put_v1(request + 5, (uint32_t)capacity);
    if (!spx_policy_files_send_v1(request, sizeof request) ||
        !spx_policy_files_send_v1(path.ptr, (size_t)path_length) ||
        fflush(stdout) != 0 ||
        !spx_policy_files_receive_v1(answer, sizeof answer))
        return SPX_FILESYSTEM_IO_FAILURE_V1;
    uint32_t code = spx_policy_files_word_v1(answer);
    uint32_t length = spx_policy_files_word_v1(answer + 4);
    if (code > SPX_FILESYSTEM_INVALID_FILE_TYPE_V1 || (uint64_t)length > capacity ||
        (code != UINT32_C(0) && length != UINT32_C(0)) ||
        !spx_policy_files_receive_v1(destination, (size_t)length))
        return SPX_FILESYSTEM_IO_FAILURE_V1;
    *live = true;
    *written_out = (uint64_t)length;
    return code;
}

int main(void) {
    bool live = true;
    struct spx_filesystem_callbacks_v1 callbacks = {
        .context = &live, .read = spx_policy_files_read_v1, .write_new = NULL, .settle = NULL
    };
    struct spx_filesystem_command_result_v1 result;
    /* A broken pipe or answer ends without a result, which the host refuses. */
    if (spx_run_filesystem_command_v1(&callbacks, &result) != 1 || !live) return 2;
    uint8_t settled[5] = { result.semantic_success ? UINT8_C(2) : UINT8_C(3) };
    uint32_t value = UINT32_C(0);
    if (result.semantic_success) value = result.matched ? UINT32_C(1) : UINT32_C(0);
    else if (strcmp(result.status_domain, SPX_FILESYSTEM_STATUS_DOMAIN_V1) == 0)
        value = result.status_code;
    spx_policy_files_put_v1(settled + 1, value);
    return spx_policy_files_send_v1(settled, sizeof settled) && fflush(stdout) == 0 ? 0 : 2;
}
