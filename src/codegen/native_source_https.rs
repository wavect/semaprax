//! GET-only single-file native runs. The invocation host owns the policy and
//! TLS transport. The child has a private duplex channel instead of stdin.
//! Frames use two native-endian u32 words on the same machine, then the
//! indicated number of bytes. No program output is parsed as a request.

use crate::ast::Program;
use crate::diagnostic::Diagnostic;

/// Emit an invocation-bound command, never an independently networked binary.
pub fn emit_c_with_source_https(program: &Program) -> Result<String, Diagnostic> {
    let resolved = crate::hir::resolve(program).map_err(super::first_backend_diagnostic)?;
    crate::source_command::validate_https_get(&resolved)?;
    crate::source_command::refuse_https_redirect(&resolved)?;
    super::reject_native_rust_for_native(&resolved)?;
    let labels = super::contract_labels(program, &resolved);
    let source = super::emit_hir_c_with_labels(
        &resolved,
        &labels,
        super::NativeOutputProfile::SourceCommand,
        None,
    )?;
    let source = super::native_source_command::single_file_limits(source)?;
    super::native_output_stream::publish_as_written(source)
}

pub(super) const RUNTIME: &str = r#"
#include <errno.h>
#include <unistd.h>

static bool spx_get_send_v1(const void *data, size_t count) {
    const uint8_t *cursor = data;
    while (count != 0u) {
        ssize_t n = write(STDIN_FILENO, cursor, count);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) return false;
        cursor += (size_t)n;
        count -= (size_t)n;
    }
    return true;
}

static bool spx_get_receive_v1(void *data, size_t count) {
    uint8_t *cursor = data;
    while (count != 0u) {
        ssize_t n = read(STDIN_FILENO, cursor, count);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) return false;
        cursor += (size_t)n;
        count -= (size_t)n;
    }
    return true;
}

static spx_status_token spx_get_failure_v1(struct spx_context *ctx, uint32_t code) {
    spx_status_token token = SPX_STATUS_SUCCESS;
    if (!spx_status_record_adapter(ctx, "semaprax.http.v1", code,
            SPX_STATUS_CLASS_ADAPTER, SPX_RETRYABILITY_FALSE, &token))
        spx_runtime_invariant_failure("GET status could not be recorded");
    return token;
}

static __attribute__((unused)) spx_status_token spx_host_https_get_v1(
    struct spx_context *ctx, spx_slice_u8_v1 url, uint64_t max, spx_bytes_v1 *out
) {
    *out = (spx_bytes_v1){0};
    spx_slice_u8_require_shape(url);
    if (url.len == 0 || url.len > 2048 || memchr(url.ptr, 0, (size_t)url.len) != NULL ||
        !spx_command_utf8_v1(url.ptr, url.len))
        return spx_get_failure_v1(ctx, 1);
    if (max == 0 || max > 65536) return spx_get_failure_v1(ctx, 4);
    const uint32_t request[2] = {(uint32_t)url.len, (uint32_t)max};
    uint32_t reply[2] = {0};
    if (!spx_get_send_v1(request, sizeof(request)) ||
        !spx_get_send_v1(url.ptr, (size_t)url.len) ||
        !spx_get_receive_v1(reply, sizeof(reply)) || reply[0] > 6 || reply[1] > max)
        return spx_get_failure_v1(ctx, 3);
    if (reply[0] != 0) return spx_get_failure_v1(ctx, reply[0]);
    if (reply[1] == 0) return SPX_STATUS_SUCCESS;
    uint8_t *bytes = malloc(reply[1]);
    if (bytes == NULL || !spx_get_receive_v1(bytes, reply[1])) {
        free(bytes);
        return spx_get_failure_v1(ctx, 3);
    }
    out->ptr = bytes;
    out->len = reply[1];
    return SPX_STATUS_SUCCESS;
}
"#;
