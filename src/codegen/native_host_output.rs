//! Bounded, invocation-local native stdout transcript support.
//!
//! This is deliberately a memory sink. It never calls libc I/O and publishes
//! bytes to caller-owned storage only after the root function succeeds.

use super::COutput;

pub(super) const RUN_SYMBOL: &str = "spx_stdout_transcript_run_v1";

/// Emit the additive two-channel staging runtime of Bounded Language Command
/// I/O v1. A write over the combined budget returns the command-output status.
pub(super) fn emit_language_command_runtime(output: &mut impl COutput) {
    output.push_str(CAPACITY_C);
    output.push_str(APPEND_STATUS_C);
    output.push_str(STAGING_C);
    output.push_str(WRITE_RUNTIME_C);
}

/// The same runtime for the slices of the stdin-stream profiles, which carry
/// the epoch of the chunk that they view.
pub(super) fn emit_stream_command_runtime(output: &mut impl COutput) {
    output.push_str(CAPACITY_C);
    output.push_str(APPEND_STATUS_C);
    output.push_str(STAGING_C);
    output.push_str(&WRITE_RUNTIME_C.replacen(SHAPE_C, EPOCH_C, 1));
}

/// Emit the single-write runtime of a command-line program, where a write over
/// the budget ends the process with nothing published.
pub(super) fn emit_source_command_runtime(output: &mut impl COutput) {
    emit_language_command_runtime(output);
    output.push_str(SOURCE_WRITE_RUNTIME_C);
}

/// [`emit_source_command_runtime`] for a process that says after a failure
/// report how much output it had staged: the text of
/// `source_command::Unpublished::report`.
pub(super) fn emit_reporting_source_command_runtime(output: &mut impl COutput) {
    emit_language_command_runtime(output);
    output.push_str(
        &UNPUBLISHED_C
            .replace("{reason}", crate::source_command::UNPUBLISHED_REASON)
            .replace(
                "{limit}",
                &crate::source_command::UNPUBLISHED_LINES.to_string(),
            ),
    );
    output.push_str(&SOURCE_WRITE_RUNTIME_C.replacen(
        "        exit(1);\n",
        "        spx_source_command_unpublished_v1(\n            (const struct spx_command_output_staging_v1 *)spx_ctx->target_state);\n        exit(1);\n",
        1,
    ));
}

const UNPUBLISHED_C: &str = r#"static __attribute__((unused)) uint64_t spx_source_command_lines_v1(const uint8_t *bytes, uint64_t length) {
    uint64_t lines = UINT64_C(0);
    for (uint64_t at = UINT64_C(0); at < length; ++at) {
        if (bytes[at] == (uint8_t)'\n' || at + UINT64_C(1) == length) ++lines;
    }
    return lines;
}

/* The last {limit} lines of one channel, each marked. */
static __attribute__((unused)) void spx_source_command_unpublished_lines_v1(
    const char *name, const uint8_t *bytes, uint64_t length, uint64_t lines
) {
    uint64_t earlier = lines > UINT64_C({limit}) ? lines - UINT64_C({limit}) : UINT64_C(0);
    if (earlier != UINT64_C(0))
        fprintf(stderr, "  unpublished %s: (%llu earlier line%s not shown)\n", name,
            (unsigned long long)earlier, earlier == UINT64_C(1) ? "" : "s");
    uint64_t start = UINT64_C(0);
    for (uint64_t at = UINT64_C(0); at < length; ++at) {
        if (bytes[at] != (uint8_t)'\n' && at + UINT64_C(1) != length) continue;
        uint64_t end = bytes[at] == (uint8_t)'\n' ? at : length;
        if (earlier != UINT64_C(0)) {
            --earlier;
        } else {
            fprintf(stderr, "  unpublished %s: ", name);
            (void)fwrite(bytes + start, 1u, (size_t)(end - start), stderr);
            fputs("\n", stderr);
        }
        start = at + UINT64_C(1);
    }
}

static __attribute__((unused)) void spx_source_command_unpublished_v1(const struct spx_command_output_staging_v1 *staged) {
    uint64_t bytes = staged->stdout_length + staged->stderr_length;
    if (bytes == UINT64_C(0)) return;
    uint64_t out = spx_source_command_lines_v1(staged->stdout_bytes, staged->stdout_length);
    uint64_t err = spx_source_command_lines_v1(staged->stderr_bytes, staged->stderr_length);
    uint64_t lines = out + err;
    fprintf(stderr, "  not published: %llu line%s (%llu byte%s) of output; {reason}\n",
        (unsigned long long)lines, lines == UINT64_C(1) ? "" : "s",
        (unsigned long long)bytes, bytes == UINT64_C(1) ? "" : "s");
    spx_source_command_unpublished_lines_v1("stdout", staged->stdout_bytes, staged->stdout_length, out);
    spx_source_command_unpublished_lines_v1("stderr", staged->stderr_bytes, staged->stderr_length, err);
}

"#;

const SHAPE_C: &str = "spx_slice_u8_require_shape(value);";
const EPOCH_C: &str = "spx_slice_u8_require_text_view_valid(value);";
const CAPACITY_C: &str = "#define SPX_COMMAND_OUTPUT_CAPACITY_V1 UINT64_C(65536)\n";

const SOURCE_WRITE_RUNTIME_C: &str = r#"static uint64_t spx_host_command_write_or_exit_v1(
    struct spx_context *spx_ctx,
    spx_slice_u8_v1 value,
    bool stderr_channel
) {
    uint64_t written = UINT64_C(0);
    spx_status_token status =
        spx_host_command_output_write_checked_v1(spx_ctx, value, stderr_channel, &written);
    if (status != SPX_STATUS_SUCCESS) {
        (void)spx_public_failure(spx_ctx, status);
        exit(1);
    }
    return written;
}

static uint64_t spx_host_command_stdout_write_v1(
    struct spx_context *spx_ctx,
    spx_slice_u8_v1 value
) {
    return spx_host_command_write_or_exit_v1(spx_ctx, value, false);
}

static uint64_t spx_host_command_stderr_write_v1(
    struct spx_context *spx_ctx,
    spx_slice_u8_v1 value
) {
    return spx_host_command_write_or_exit_v1(spx_ctx, value, true);
}

"#;

const STAGING_C: &str = r#"struct spx_command_output_staging_v1 {
    uint64_t stdout_length;
    uint64_t stderr_length;
    uint8_t stdout_bytes[SPX_COMMAND_OUTPUT_CAPACITY_V1];
    uint8_t stderr_bytes[SPX_COMMAND_OUTPUT_CAPACITY_V1];
};

"#;

const WRITE_RUNTIME_C: &str = r#"static __attribute__((unused)) spx_status_token spx_host_command_output_write_checked_v1(
    struct spx_context *spx_ctx,
    spx_slice_u8_v1 value,
    bool stderr_channel,
    uint64_t *result_out
) {
    spx_slice_u8_require_shape(value);
    if (spx_ctx == NULL || spx_ctx->target_state == NULL || result_out == NULL) {
        spx_runtime_invariant_failure("command output state is unavailable");
    }
    *result_out = UINT64_C(0);
    struct spx_command_output_staging_v1 *staging =
        (struct spx_command_output_staging_v1 *)spx_ctx->target_state;
    uint64_t other = stderr_channel ? staging->stdout_length : staging->stderr_length;
    if (other > SPX_COMMAND_OUTPUT_CAPACITY_V1 ||
        value.len > SPX_COMMAND_OUTPUT_CAPACITY_V1 - other) {
        spx_status_token token = SPX_STATUS_SUCCESS;
        if (!spx_status_record_adapter(
            spx_ctx,
            SPX_COMMAND_OUTPUT_STATUS_DOMAIN_V1,
            SPX_COMMAND_OUTPUT_CAPACITY_FAILURE_V1,
            SPX_STATUS_CLASS_ADAPTER,
            SPX_RETRYABILITY_FALSE,
            &token
        )) {
            spx_runtime_invariant_failure("command output status could not be recorded");
        }
        return token;
    }
    uint8_t *destination = stderr_channel ? staging->stderr_bytes : staging->stdout_bytes;
    if (value.len != UINT64_C(0)) {
        memcpy(destination, value.ptr, (size_t)value.len);
    }
    if (stderr_channel) {
        staging->stderr_length = value.len;
    } else {
        staging->stdout_length = value.len;
    }
    *result_out = value.len;
    return SPX_STATUS_SUCCESS;
}

static __attribute__((unused)) spx_status_token spx_host_command_stdout_write_checked_v1(
    struct spx_context *spx_ctx,
    spx_slice_u8_v1 value,
    uint64_t *result_out
) {
    return spx_host_command_output_write_checked_v1(spx_ctx, value, false, result_out);
}

static __attribute__((unused)) spx_status_token spx_host_command_stderr_write_checked_v1(
    struct spx_context *spx_ctx,
    spx_slice_u8_v1 value,
    uint64_t *result_out
) {
    return spx_host_command_output_write_checked_v1(spx_ctx, value, true, result_out);
}

"#;

/// Emit the additive line-command output runtime with its fallible cumulative
/// appends. A selected command cannot mix them with single writes, but the
/// program may hold uncalled functions that contain such a write.
pub(super) fn emit_line_command_runtime(output: &mut impl COutput) {
    emit_language_command_runtime(output);
    output.push_str(APPEND_RUNTIME_C);
}

/// Emit the append helpers beside a single-write runtime, whose staging carrier
/// they share.
pub(super) fn emit_command_append_runtime(output: &mut impl COutput) {
    output.push_str(APPEND_RUNTIME_C);
}

const APPEND_STATUS_C: &str = r##"#define SPX_COMMAND_OUTPUT_STATUS_DOMAIN_V1 "semaprax.command-output.v1"
#define SPX_COMMAND_OUTPUT_CAPACITY_FAILURE_V1 UINT32_C(1)

"##;

const APPEND_RUNTIME_C: &str = r##"static __attribute__((unused)) spx_status_token spx_host_command_output_append_v1(
    struct spx_context *spx_ctx,
    spx_slice_u8_v1 value,
    bool stderr_channel,
    uint64_t *result_out
) {
    /* The budget below decides about the length. */
    spx_slice_u8_require_shape(value);
    if (spx_ctx == NULL || spx_ctx->target_state == NULL || result_out == NULL) {
        spx_runtime_invariant_failure("command append state is unavailable");
    }
    *result_out = UINT64_C(0);
    struct spx_command_output_staging_v1 *staging =
        (struct spx_command_output_staging_v1 *)spx_ctx->target_state;
    if (staging->stdout_length > SPX_COMMAND_OUTPUT_CAPACITY_V1 ||
        staging->stderr_length >
            SPX_COMMAND_OUTPUT_CAPACITY_V1 - staging->stdout_length ||
        value.len > SPX_COMMAND_OUTPUT_CAPACITY_V1 -
            staging->stdout_length - staging->stderr_length) {
        spx_status_token token = SPX_STATUS_SUCCESS;
        if (!spx_status_record_adapter(
            spx_ctx,
            SPX_COMMAND_OUTPUT_STATUS_DOMAIN_V1,
            SPX_COMMAND_OUTPUT_CAPACITY_FAILURE_V1,
            SPX_STATUS_CLASS_ADAPTER,
            SPX_RETRYABILITY_FALSE,
            &token
        )) {
            spx_runtime_invariant_failure("command output status could not be recorded");
        }
        return token;
    }
    uint64_t offset = stderr_channel ? staging->stderr_length : staging->stdout_length;
    uint8_t *destination = stderr_channel ? staging->stderr_bytes : staging->stdout_bytes;
    if (value.len != UINT64_C(0)) {
        memcpy(destination + (size_t)offset, value.ptr, (size_t)value.len);
    }
    if (stderr_channel) {
        staging->stderr_length += value.len;
    } else {
        staging->stdout_length += value.len;
    }
    *result_out = value.len;
    return SPX_STATUS_SUCCESS;
}

static __attribute__((unused)) spx_status_token spx_host_command_stdout_append_v1(
    struct spx_context *spx_ctx,
    spx_slice_u8_v1 value,
    uint64_t *result_out
) {
    return spx_host_command_output_append_v1(spx_ctx, value, false, result_out);
}

static __attribute__((unused)) spx_status_token spx_host_command_stderr_append_v1(
    struct spx_context *spx_ctx,
    spx_slice_u8_v1 value,
    uint64_t *result_out
) {
    return spx_host_command_output_append_v1(spx_ctx, value, true, result_out);
}

"##;

pub(super) fn emit_runtime(output: &mut impl COutput) {
    output.push_str(
        r#"#define SPX_STDOUT_TRANSCRIPT_CAPACITY_V1 UINT64_C(65536)

struct spx_stdout_staging_v1 {
    uint64_t length;
    uint8_t bytes[SPX_STDOUT_TRANSCRIPT_CAPACITY_V1];
};

struct spx_stdout_transcript_result_v1 {
    int64_t value;
    uint64_t transcript_length;
    uint8_t transcript[SPX_STDOUT_TRANSCRIPT_CAPACITY_V1];
};

static spx_status_token spx_host_stdout_write_checked_v1(
    struct spx_context *spx_ctx,
    spx_slice_u8_v1 value,
    uint64_t *result_out
) {
    spx_slice_u8_require_shape(value);
    if (spx_ctx == NULL || spx_ctx->target_state == NULL || result_out == NULL) {
        spx_runtime_invariant_failure("stdout transcript state is unavailable");
    }
    *result_out = UINT64_C(0);
    struct spx_stdout_staging_v1 *staging =
        (struct spx_stdout_staging_v1 *)spx_ctx->target_state;
    if (value.len > SPX_STDOUT_TRANSCRIPT_CAPACITY_V1) {
        spx_status_token token = SPX_STATUS_SUCCESS;
        if (!spx_status_record_adapter(
            spx_ctx,
            "semaprax.command-output.v1",
            UINT32_C(1),
            SPX_STATUS_CLASS_ADAPTER,
            SPX_RETRYABILITY_FALSE,
            &token
        )) {
            spx_runtime_invariant_failure("stdout transcript status could not be recorded");
        }
        return token;
    }
    if (value.len != UINT64_C(0)) {
        memcpy(staging->bytes, value.ptr, (size_t)value.len);
    }
    staging->length = value.len;
    *result_out = value.len;
    return SPX_STATUS_SUCCESS;
}

"#,
    );
}

pub(super) fn emit_root_wrapper(output: &mut impl COutput, root_symbol: &str) {
    writeln!(
        output,
        r#"int {RUN_SYMBOL}(struct spx_stdout_transcript_result_v1 *result_out) {{
    if (result_out == NULL) return 0;
    memset(result_out, 0, sizeof(*result_out));
    struct spx_stdout_staging_v1 staging = {{0}};
    struct spx_status_entry spx_status_entries[UINT32_C(1)];
    struct spx_context spx_ctx = {{0}};
    if (!spx_context_init(
        &spx_ctx,
        UINT64_C(1),
        spx_status_entries,
        UINT32_C(1),
        NULL,
        NULL,
        &staging
    )) return 0;
    int64_t value = INT64_C(0);
    spx_status_token status = {root_symbol}(&spx_ctx, &value);
    if (status != SPX_STATUS_SUCCESS) {{
        memset(&staging, 0, sizeof(staging));
        return 0;
    }}
    result_out->value = value;
    if (staging.length != UINT64_C(0)) {{
        memcpy(result_out->transcript, staging.bytes, (size_t)staging.length);
    }}
    result_out->transcript_length = staging.length;
    memset(&staging, 0, sizeof(staging));
    return 1;
}}
"#
    )
    .expect("writing native stdout wrapper cannot fail");
}
