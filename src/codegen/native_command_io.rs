//! Explicit injected native command I/O for Bounded Language Command I/O v1.
//!
//! Generated SEMAPRAX functions see only the invocation context. The process
//! adapter snapshots argv and stdin completely before starting the selected
//! root and performs physical writes only after semantic settlement.

use super::COutput;

pub(super) const RUN_SYMBOL: &str = "spx_language_command_run_v1";

pub(super) fn emit_runtime(output: &mut impl COutput) {
    emit_input_runtime(output, Metering::None);
}

enum Metering {
    None,
    Invocation,
    Frames,
}

fn emit_input_runtime(output: &mut impl COutput, metering: Metering) {
    output.push_str(
        r#"#define SPX_COMMAND_ARGUMENT_LIMIT_V1 UINT32_C(16)
#define SPX_COMMAND_INPUT_CAPACITY_V1 UINT64_C(65536)
#define SPX_COMMAND_INPUT_STATUS_DOMAIN_V1 "semaprax.command-input.v1"
#define SPX_COMMAND_INPUT_ARGUMENT_RANGE_V1 UINT32_C(1)
#define SPX_COMMAND_INPUT_INVALID_UTF8_V1 UINT32_C(2)
#define SPX_COMMAND_INPUT_STDIN_FAILURE_V1 UINT32_C(3)
#define SPX_COMMAND_INPUT_CAPACITY_FAILURE_V1 UINT32_C(4)

struct spx_language_command_input_v1 {
    uint32_t argument_count;
    spx_str_v1 arguments[SPX_COMMAND_ARGUMENT_LIMIT_V1];
    spx_slice_u8_v1 stdin_snapshot;
};

struct spx_language_command_state_v1 {
    /* First-member layout is intentional: the two-channel output helpers
       authenticate target_state through this exact prefix. */
    struct spx_command_output_staging_v1 output;
    const struct spx_language_command_input_v1 *input;
    bool stdin_consumed;
"#,
    );
    if !matches!(metering, Metering::None) {
        output.push_str("    uint64_t budget_used[4];\n");
    }
    if matches!(metering, Metering::Frames) {
        output.push_str("    struct spx_line_frame_v1 *budget_frame;\n");
    }
    output.push_str(
        r#"};

_Static_assert(
    offsetof(struct spx_language_command_state_v1, output) == 0,
    "command output staging must be the target-state prefix"
);

struct spx_language_command_result_v1 {
    bool semantic_success;
    bool matched;
    uint32_t status_code;
    spx_status_class status_class;
    spx_retryability status_retryability;
    char status_domain[SPX_STATUS_DOMAIN_MAX_BYTES];
    uint64_t stdout_length;
    uint64_t stderr_length;
    uint8_t stdout_bytes[SPX_COMMAND_OUTPUT_CAPACITY_V1];
    uint8_t stderr_bytes[SPX_COMMAND_OUTPUT_CAPACITY_V1];
};

static bool spx_utf8_within_v1(const uint8_t *bytes, uint64_t length, uint64_t capacity) {
    if (length > capacity ||
        (length == UINT64_C(0) ? bytes != NULL : bytes == NULL)) {
        return false;
    }
    uint64_t offset = UINT64_C(0);
    while (offset < length) {
        uint8_t first = bytes[offset];
        uint64_t width;
        if (first <= UINT8_C(0x7f)) {
            width = UINT64_C(1);
        } else if (first >= UINT8_C(0xc2) && first <= UINT8_C(0xdf)) {
            width = UINT64_C(2);
        } else if (first >= UINT8_C(0xe0) && first <= UINT8_C(0xef)) {
            width = UINT64_C(3);
        } else if (first >= UINT8_C(0xf0) && first <= UINT8_C(0xf4)) {
            width = UINT64_C(4);
        } else {
            return false;
        }
        if (width > length - offset) return false;
        if (width >= UINT64_C(2)) {
            uint8_t second = bytes[offset + UINT64_C(1)];
            if ((second & UINT8_C(0xc0)) != UINT8_C(0x80) ||
                (first == UINT8_C(0xe0) && second < UINT8_C(0xa0)) ||
                (first == UINT8_C(0xed) && second > UINT8_C(0x9f)) ||
                (first == UINT8_C(0xf0) && second < UINT8_C(0x90)) ||
                (first == UINT8_C(0xf4) && second > UINT8_C(0x8f))) {
                return false;
            }
        }
        for (uint64_t tail = UINT64_C(2); tail < width; ++tail) {
            if ((bytes[offset + tail] & UINT8_C(0xc0)) != UINT8_C(0x80)) {
                return false;
            }
        }
        offset += width;
    }
    return true;
}

static bool spx_command_utf8_v1(const uint8_t *bytes, uint64_t length) {
    return spx_utf8_within_v1(bytes, length, SPX_COMMAND_INPUT_CAPACITY_V1);
}

static bool spx_command_argument_is_valid_v1(spx_str_v1 value) {
    if (!spx_command_utf8_v1(value.data, value.len)) return false;
    for (uint64_t index = UINT64_C(0); index < value.len; ++index) {
        if (value.data[index] == UINT8_C(0)) return false;
    }
    return true;
}

static bool spx_language_command_input_is_valid_v1(
    const struct spx_language_command_input_v1 *input
) {
    if (input == NULL || input->argument_count > SPX_COMMAND_ARGUMENT_LIMIT_V1) {
        return false;
    }
    uint64_t total = UINT64_C(0);
    for (uint32_t index = UINT32_C(0); index < input->argument_count; ++index) {
        spx_str_v1 value = input->arguments[index];
        if (!spx_command_argument_is_valid_v1(value) ||
            value.len > SPX_COMMAND_INPUT_CAPACITY_V1 - total) {
            return false;
        }
        total += value.len;
    }
    spx_slice_u8_v1 bytes = input->stdin_snapshot;
    if (bytes.len > SPX_COMMAND_INPUT_CAPACITY_V1 - total ||
        (bytes.len == UINT64_C(0) ? bytes.ptr != NULL : bytes.ptr == NULL)) {
        return false;
    }
    return true;
}

static spx_status_token spx_command_input_status_v1(
    struct spx_context *spx_ctx,
    uint32_t code
) {
    if (code < SPX_COMMAND_INPUT_ARGUMENT_RANGE_V1 ||
        code > SPX_COMMAND_INPUT_CAPACITY_FAILURE_V1) {
        spx_runtime_invariant_failure("command input status is outside the closed table");
    }
    spx_status_token token = SPX_STATUS_SUCCESS;
    if (!spx_status_record_adapter(
        spx_ctx,
        SPX_COMMAND_INPUT_STATUS_DOMAIN_V1,
        code,
        SPX_STATUS_CLASS_ADAPTER,
        SPX_RETRYABILITY_FALSE,
        &token
    )) {
        spx_runtime_invariant_failure("command input status could not be recorded");
    }
    return token;
}

static struct spx_language_command_state_v1 *spx_command_state_v1(
    struct spx_context *spx_ctx
) {
    if (spx_ctx == NULL || spx_ctx->target_state == NULL) {
        spx_runtime_invariant_failure("command input state is unavailable");
    }
    struct spx_language_command_state_v1 *state =
        (struct spx_language_command_state_v1 *)spx_ctx->target_state;
    if (state->input == NULL) {
        spx_runtime_invariant_failure("command input snapshot is unavailable");
    }
    return state;
}

static spx_status_token spx_host_args_len_v1(
    struct spx_context *spx_ctx,
    uint64_t *result_out
) {
    if (result_out == NULL) {
        spx_runtime_invariant_failure("args_len result slot is unavailable");
    }
    struct spx_language_command_state_v1 *state = spx_command_state_v1(spx_ctx);
    *result_out = (uint64_t)state->input->argument_count;
    return SPX_STATUS_SUCCESS;
}

static spx_status_token spx_host_arg_utf8_v1(
    struct spx_context *spx_ctx,
    uint64_t index,
    spx_str_v1 *result_out
) {
    if (result_out == NULL) {
        spx_runtime_invariant_failure("arg_utf8 result slot is unavailable");
    }
    *result_out = (spx_str_v1){ .data = NULL, .len = UINT64_C(0) };
    struct spx_language_command_state_v1 *state = spx_command_state_v1(spx_ctx);
    if (index >= (uint64_t)state->input->argument_count) {
        return spx_command_input_status_v1(
            spx_ctx,
            SPX_COMMAND_INPUT_ARGUMENT_RANGE_V1
        );
    }
    spx_str_v1 value = state->input->arguments[index];
    if (!spx_command_utf8_v1(value.data, value.len)) {
        return spx_command_input_status_v1(
            spx_ctx,
            SPX_COMMAND_INPUT_INVALID_UTF8_V1
        );
    }
    *result_out = value;
    return SPX_STATUS_SUCCESS;
}

static spx_status_token spx_host_stdin_read_v1(
    struct spx_context *spx_ctx,
    spx_bytes_v1 *result_out
) {
    if (result_out == NULL) {
        spx_runtime_invariant_failure("stdin_read result slot is unavailable");
    }
    *result_out = (spx_bytes_v1){ .ptr = NULL, .len = UINT64_C(0) };
    struct spx_language_command_state_v1 *state = spx_command_state_v1(spx_ctx);
    if (state->stdin_consumed) {
        return spx_command_input_status_v1(
            spx_ctx,
            SPX_COMMAND_INPUT_STDIN_FAILURE_V1
        );
    }
    spx_slice_u8_v1 value = state->input->stdin_snapshot;
    if (value.len > SPX_COMMAND_INPUT_CAPACITY_V1 ||
        (value.len == UINT64_C(0) ? value.ptr != NULL : value.ptr == NULL)) {
        return spx_command_input_status_v1(
            spx_ctx,
            SPX_COMMAND_INPUT_CAPACITY_FAILURE_V1
        );
    }
    if (value.len != UINT64_C(0)) {
        uint8_t *copy = (uint8_t *)malloc((size_t)value.len);
        if (copy == NULL) {
            return spx_command_input_status_v1(
                spx_ctx,
                SPX_COMMAND_INPUT_STDIN_FAILURE_V1
            );
        }
        memcpy(copy, value.ptr, (size_t)value.len);
        result_out->ptr = copy;
        result_out->len = value.len;
    }
    state->stdin_consumed = true;
    return SPX_STATUS_SUCCESS;
}

"#,
    );
}

/// Emit the same authenticated input runtime for the additive line profile and
/// retain its closed operation table even when one valid command does not call
/// every input operation. The legacy v6 projection remains byte-for-byte
/// unchanged because only v7 calls this wrapper.
pub(super) fn emit_line_runtime(output: &mut impl COutput) {
    emit_runtime(output);
    emit_line_table(output);
}

fn emit_limits(
    output: &mut impl COutput,
    prefix: &str,
    limits: [crate::hosted_interpreter::EffectLimit; 4],
) {
    for (name, values) in [
        ("min", limits.map(|v| v.minimum)),
        ("max", limits.map(|v| v.maximum.unwrap_or(u64::MAX))),
    ] {
        let [a, b, c, d] = values;
        writeln!(
            output,
            "static const uint64_t {prefix}_{name}_v1[4] = {{UINT64_C({a}), UINT64_C({b}), UINT64_C({c}), UINT64_C({d})}};"
        ).expect("line budget constants");
    }
}

pub(super) fn emit_frame_entry(
    output: &mut impl COutput,
    limits: &crate::hosted_interpreter::CommandEffectLimits,
) {
    emit_limits(output, "spx_frame", limits.as_array());
    output.push_str(
        r#"    struct spx_language_command_state_v1 *spx_state = spx_command_state_v1(spx_ctx);
    struct spx_line_frame_v1 spx_frame = {
        .parent = spx_state->budget_frame,
        .minimum = spx_frame_min_v1,
        .maximum = spx_frame_max_v1
    };
    spx_state->budget_frame = &spx_frame;
"#,
    );
}

pub(super) fn emit_budgeted_runtime(
    output: &mut impl COutput,
    limits: [crate::hosted_interpreter::EffectLimit; 4],
    framed: bool,
) {
    emit_input_runtime(
        output,
        if framed {
            Metering::Frames
        } else {
            Metering::Invocation
        },
    );
    emit_line_table(output);
    emit_limits(output, "spx_line", limits);
    output.push_str(
        r#"static spx_status_token spx_line_denied_v1(struct spx_context *ctx, uint32_t code) {
    spx_status_token token = SPX_STATUS_SUCCESS;
    if (!spx_status_record_adapter(ctx, "semaprax.command-budget.v1", code,
        SPX_STATUS_CLASS_ADAPTER, SPX_RETRYABILITY_FALSE, &token)) {
        spx_runtime_invariant_failure("command budget status could not be recorded");
    }
    return token;
}

"#,
    );
    if framed {
        output.push_str(
            r#"struct spx_line_frame_v1 {
    struct spx_line_frame_v1 *parent;
    const uint64_t *minimum;
    const uint64_t *maximum;
    uint64_t used[4];
};

static spx_status_token spx_line_leave_v1(
    struct spx_context *ctx, struct spx_line_frame_v1 *frame, spx_status_token status
) {
    struct spx_language_command_state_v1 *state = spx_command_state_v1(ctx);
    if (state->budget_frame != frame)
        spx_runtime_invariant_failure("command budget frame mismatch");
    state->budget_frame = frame->parent;
    if (status != SPX_STATUS_SUCCESS) return status;
    for (uint32_t i = 0; i < UINT32_C(4); ++i) {
        if (frame->used[i] < frame->minimum[i])
            return spx_line_denied_v1(ctx, i + UINT32_C(5));
    }
    return SPX_STATUS_SUCCESS;
}

"#,
        );
    }
    output.push_str(r#"static __attribute__((unused)) spx_status_token spx_line_charge_v1(struct spx_context *ctx, uint32_t index) {
    struct spx_language_command_state_v1 *state = spx_command_state_v1(ctx);
"#);
    if framed {
        output.push_str(r#"    for (const struct spx_line_frame_v1 *f = state->budget_frame; f != NULL; f = f->parent) {
        if (f->used[index] >= f->maximum[index])
            return spx_line_denied_v1(ctx, index + UINT32_C(1));
    }
"#);
    }
    output.push_str(
        r#"    if (state->budget_used[index] >= spx_line_max_v1[index])
        return spx_line_denied_v1(ctx, index + UINT32_C(1));
"#,
    );
    if framed {
        // A refusal must leave *all* counters untouched, even in a child
        // whose own guard passed before an ancestor refused the operation.
        output.push_str(
            r#"    for (struct spx_line_frame_v1 *f = state->budget_frame; f != NULL; f = f->parent)
        f->used[index]++;
"#,
        );
    }
    output.push_str(
        r#"    state->budget_used[index]++;
    return SPX_STATUS_SUCCESS;
}

static spx_status_token spx_line_minimum_v1(struct spx_context *ctx) {
    struct spx_language_command_state_v1 *state = spx_command_state_v1(ctx);
    for (uint32_t i = 0; i < UINT32_C(4); ++i) {
        if (state->budget_used[i] < spx_line_min_v1[i])
            return spx_line_denied_v1(ctx, i + UINT32_C(5));
    }
    return SPX_STATUS_SUCCESS;
}

"#,
    );
}

/// Compile invocation and per-call operation limits into a line command.
/// Configured functions must return a Copy scalar. Event collection remains
/// interpreter-only, so callers must select zero retained events.
pub fn emit_hir_c_with_line_command_frames(
    program: &crate::hir::ResolvedProgram,
    command_id: &str,
    budget: &crate::hosted_interpreter::HostedCommandBudget,
    policy: &crate::hosted_interpreter::HostedPublicationPolicy,
) -> Result<String, crate::diagnostic::Diagnostic> {
    if budget.functions.is_empty() && budget.max_events == 0 {
        return emit_hir_c_with_line_command_policy(
            program,
            command_id,
            &budget.invocation,
            policy,
        );
    }
    crate::interpreter::hosted_budget::validate_command_frames(program, command_id, budget)?;
    let command = super::validate_line_profile(program, command_id)?;
    let source = super::native_emit::emit_framed_line(program, command, budget, *policy)?;
    super::native_clock::attach(program, source)
}

/// Emit a budgeted line command with explicit post-settlement release rules.
pub fn emit_hir_c_with_line_command_policy(
    program: &crate::hir::ResolvedProgram,
    command_id: &str,
    limits: &crate::hosted_interpreter::CommandEffectLimits,
    policy: &crate::hosted_interpreter::HostedPublicationPolicy,
) -> Result<String, crate::diagnostic::Diagnostic> {
    if !limits.valid() {
        return Err(super::backend_error("line command minimum exceeds maximum"));
    }
    super::emit_line_profile(
        program,
        command_id,
        super::NativeOutputProfile::PolicyLine(limits.as_array(), *policy),
    )
}

pub(super) fn emit_publication_runtime(
    output: &mut impl COutput,
    policy: crate::hosted_interpreter::HostedPublicationPolicy,
) {
    output.push_str("static spx_status_token spx_line_publication_v1(struct spx_context *ctx) {\n    struct spx_language_command_state_v1 *state = spx_command_state_v1(ctx);\n    (void)state;\n");
    if !policy.allow_stdout {
        output.push_str("    if (state->output.stdout_length != UINT64_C(0)) return spx_line_denied_v1(ctx, UINT32_C(9));\n");
    }
    if !policy.allow_stderr {
        output.push_str("    if (state->output.stderr_length != UINT64_C(0)) return spx_line_denied_v1(ctx, UINT32_C(10));\n");
    }
    if let Some(max) = policy
        .max_stdout_bytes
        .filter(|max| (*max as u128) < u64::MAX as u128)
    {
        writeln!(output, "    if (state->output.stdout_length > UINT64_C({max})) return spx_line_denied_v1(ctx, UINT32_C(11));").expect("publication limit");
    }
    if let Some(max) = policy
        .max_stderr_bytes
        .filter(|max| (*max as u128) < u64::MAX as u128)
    {
        writeln!(output, "    if (state->output.stderr_length > UINT64_C({max})) return spx_line_denied_v1(ctx, UINT32_C(12));").expect("publication limit");
    }
    if let Some(max) = policy.max_total_bytes {
        if (max as u128) >= u64::MAX as u128 {
            output.push_str("    if (state->output.stderr_length > UINT64_MAX - state->output.stdout_length) return spx_line_denied_v1(ctx, UINT32_C(13));\n");
        } else {
            writeln!(output, "    if (state->output.stdout_length > UINT64_C({max}) || state->output.stderr_length > UINT64_C({max}) - state->output.stdout_length) return spx_line_denied_v1(ctx, UINT32_C(13));").expect("publication limit");
        }
    }
    output.push_str("    return SPX_STATUS_SUCCESS;\n}\n\n");
}

fn emit_line_table(output: &mut impl COutput) {
    output.push_str(
        r#"static __attribute__((unused)) void spx_line_command_input_table_v1(void) {
    (void)&spx_host_args_len_v1;
    (void)&spx_host_arg_utf8_v1;
    (void)&spx_host_stdin_read_v1;
}

"#,
    );
}

// Keep the ordinary entry point shared with the historical receiving oracle.
pub(super) fn emit_runner(output: &mut impl COutput, command_symbol: &str) {
    emit_runner_with_policy(output, command_symbol, false, false);
}

pub(super) fn emit_budgeted_runner(output: &mut impl COutput, command_symbol: &str) {
    emit_runner_with_policy(output, command_symbol, true, false);
}

pub(super) fn emit_publication_runner(output: &mut impl COutput, command_symbol: &str) {
    emit_runner_with_policy(output, command_symbol, true, true);
}

#[test]
fn command_runner_budget_is_opt_in() {
    let mut ordinary = String::new();
    let mut limited = String::new();
    emit_runner(&mut ordinary, "test_command");
    emit_budgeted_runner(&mut limited, "test_command");
    let minimum = "\n    if (status == SPX_STATUS_SUCCESS) status = spx_line_minimum_v1(&spx_ctx);";
    assert!(!ordinary.contains("spx_line_minimum_v1"));
    assert_eq!(limited.matches(minimum).count(), 1);
    assert_eq!(limited.replacen(minimum, "", 1), ordinary);
}

fn emit_runner_with_policy(
    output: &mut impl COutput,
    command_symbol: &str,
    budgeted: bool,
    publication: bool,
) {
    let settle = if publication {
        "\n    if (status == SPX_STATUS_SUCCESS) status = spx_line_minimum_v1(&spx_ctx);\n    if (status == SPX_STATUS_SUCCESS) status = spx_line_publication_v1(&spx_ctx);"
    } else if budgeted {
        "\n    if (status == SPX_STATUS_SUCCESS) status = spx_line_minimum_v1(&spx_ctx);"
    } else {
        ""
    };
    writeln!(
        output,
        r#"int {RUN_SYMBOL}(
    const struct spx_language_command_input_v1 *input,
    struct spx_language_command_result_v1 *result_out
) {{
    if (result_out == NULL) return 0;
    memset(result_out, 0, sizeof(*result_out));
    if (!spx_language_command_input_is_valid_v1(input)) return 0;

    struct spx_status_entry spx_status_entries[UINT32_C(1)];
    struct spx_language_command_state_v1 state = {{0}};
    state.input = input;
    struct spx_context spx_ctx = {{0}};
    if (!spx_context_init(
        &spx_ctx,
        UINT64_C(1),
        spx_status_entries,
        UINT32_C(1),
        NULL,
        NULL,
        &state
    )) return 0;

    bool matched = false;
    spx_status_token status = {command_symbol}(&spx_ctx, &matched);{settle}
    if (status != SPX_STATUS_SUCCESS) {{
        const struct spx_normalized_status *failure =
            spx_status_resolve(&spx_ctx, status);
        (void)spx_status_resolve_detail(&spx_ctx, status);
        if (failure == NULL || failure->domain_id == NULL) {{
            memset(&state, 0, sizeof(state));
            memset(result_out, 0, sizeof(*result_out));
            return 0;
        }}
        size_t domain_size = 0;
        if (!spx_status_domain_size(failure->domain_id, &domain_size) ||
            domain_size > sizeof(result_out->status_domain)) {{
            memset(&state, 0, sizeof(state));
            memset(result_out, 0, sizeof(*result_out));
            return 0;
        }}
        memcpy(result_out->status_domain, failure->domain_id, domain_size);
        result_out->status_code = failure->code;
        result_out->status_class = failure->status_class;
        result_out->status_retryability = failure->retryability;
        memset(&state, 0, sizeof(state));
        return 1;
    }}

    if (state.output.stdout_length > SPX_COMMAND_OUTPUT_CAPACITY_V1 ||
        state.output.stderr_length >
            SPX_COMMAND_OUTPUT_CAPACITY_V1 - state.output.stdout_length) {{
        memset(&state, 0, sizeof(state));
        memset(result_out, 0, sizeof(*result_out));
        return 0;
    }}
    result_out->semantic_success = true;
    result_out->matched = matched;
    if (state.output.stdout_length != UINT64_C(0)) {{
        memcpy(
            result_out->stdout_bytes,
            state.output.stdout_bytes,
            (size_t)state.output.stdout_length
        );
    }}
    if (state.output.stderr_length != UINT64_C(0)) {{
        memcpy(
            result_out->stderr_bytes,
            state.output.stderr_bytes,
            (size_t)state.output.stderr_length
        );
    }}
    result_out->stdout_length = state.output.stdout_length;
    result_out->stderr_length = state.output.stderr_length;
    memset(&state, 0, sizeof(state));
    return 1;
}}
"#
    )
    .expect("writing native language command runner cannot fail");
}

pub(super) fn emit_process_adapter(output: &mut impl COutput) {
    output.push_str(
        r#"#ifndef SPX_LANGUAGE_COMMAND_RAW_ARGUMENT_LIMIT_V1
#define SPX_LANGUAGE_COMMAND_RAW_ARGUMENT_LIMIT_V1 SPX_COMMAND_ARGUMENT_LIMIT_V1
#endif

#ifndef SPX_LANGUAGE_COMMAND_RUN_V1
#define SPX_LANGUAGE_COMMAND_RUN_V1(input, result) \
    spx_language_command_run_v1((input), (result))
#endif

#if defined(_WIN32)
#include <fcntl.h>
#include <io.h>
#include <limits.h>
#include <windows.h>
#include <wchar.h>
#else
#include <signal.h>
#endif

static int spx_language_command_fail_v1(void) {
    static const char message[] = "SEMAPRAX language command failed\n";
    (void)fwrite(message, sizeof(char), sizeof(message) - 1u, stderr);
    (void)fflush(stderr);
    return 2;
}

/* The sentence, and below it the status that ended the command. None of the
   command's own output is written, so the line names a status and no data. */
static void spx_language_command_status_v1(const char *domain, uint32_t code) {
    static const char message[] = "SEMAPRAX language command failed\n";
    (void)fwrite(message, sizeof(char), sizeof(message) - 1u, stderr);
    (void)fprintf(stderr, "  language status semaprax.status.v1/%.*s/%lu\n",
        (int)SPX_STATUS_DOMAIN_MAX_BYTES, domain, (unsigned long)code);
    (void)fflush(stderr);
}

static bool spx_language_command_read_stdin_v1(
    uint8_t *bytes,
    uint64_t capacity,
    uint64_t *length_out
) {
    if (bytes == NULL || length_out == NULL ||
        capacity > SPX_COMMAND_INPUT_CAPACITY_V1) return false;
    uint64_t length = UINT64_C(0);
    while (length < capacity) {
        size_t count = fread(
            bytes + (size_t)length,
            sizeof(uint8_t),
            (size_t)(capacity - length),
            stdin
        );
        if (count != 0u) {
            length += (uint64_t)count;
            continue;
        }
        if (feof(stdin)) {
            *length_out = length;
            return true;
        }
        return false;
    }
    int probe = fgetc(stdin);
    if (probe != EOF || ferror(stdin)) return false;
    *length_out = length;
    return true;
}

static bool spx_language_command_flush_v1(
    FILE *stream,
    const uint8_t *bytes,
    uint64_t length
) {
    if (stream == NULL || length > SPX_COMMAND_OUTPUT_CAPACITY_V1 ||
        (length != UINT64_C(0) && bytes == NULL)) return false;
    if (length != UINT64_C(0) &&
        fwrite(bytes, sizeof(uint8_t), (size_t)length, stream) != (size_t)length) {
        return false;
    }
    return fflush(stream) == 0;
}

static int spx_language_command_finish_v1(
    uint8_t *arena,
    struct spx_language_command_result_v1 *result,
    const struct spx_language_command_input_v1 *input
) {
    int exit_code = 2;
    bool reported = false;
    if (arena != NULL && result != NULL && input != NULL &&
        SPX_LANGUAGE_COMMAND_RUN_V1(input, result)) {
        if (!result->semantic_success) {
            if (result->status_domain[0] != '\0') {
                spx_language_command_status_v1(result->status_domain, result->status_code);
                reported = true;
            }
        } else if (spx_language_command_flush_v1(
            stderr,
            result->stderr_bytes,
            result->stderr_length
        ) &&
        spx_language_command_flush_v1(
            stdout,
            result->stdout_bytes,
            result->stdout_length
        )) {
            exit_code = result->matched ? 0 : 1;
        }
    }
    if (result != NULL) {
        memset(result, 0, sizeof(*result));
        free(result);
    }
    if (arena != NULL) {
        memset(arena, 0, (size_t)SPX_COMMAND_INPUT_CAPACITY_V1);
        free(arena);
    }
    return exit_code == 2 && !reported ? spx_language_command_fail_v1() : exit_code;
}

#if !defined(SPX_NO_LANGUAGE_COMMAND_PROCESS_ADAPTER)
#if defined(_WIN32)
int wmain(int argc, wchar_t **argv) {
    if (_setmode(_fileno(stderr), _O_BINARY) == -1 ||
        argc < 1 || argc > (int)SPX_LANGUAGE_COMMAND_RAW_ARGUMENT_LIMIT_V1 + 1 ||
        argv == NULL ||
        _setmode(_fileno(stdin), _O_BINARY) == -1 ||
        _setmode(_fileno(stdout), _O_BINARY) == -1) {
        return spx_language_command_fail_v1();
    }
    uint8_t *arena = (uint8_t *)malloc((size_t)SPX_COMMAND_INPUT_CAPACITY_V1);
    struct spx_language_command_result_v1 *result =
        (struct spx_language_command_result_v1 *)malloc(sizeof(*result));
    if (arena == NULL || result == NULL) {
        free(arena);
        free(result);
        return spx_language_command_fail_v1();
    }
    struct spx_language_command_input_v1 input = {0};
#if defined(SPX_HTTPS_POST_OPTIONS_V1)
    spx_https_process_options_reset_v1();
    bool spx_host_options = true;
#endif
    uint64_t used = UINT64_C(0);
    for (uint32_t index = UINT32_C(0); index < (uint32_t)(argc - 1); ++index) {
        const wchar_t *argument = argv[index + UINT32_C(1)];
        if (argument == NULL) return spx_language_command_finish_v1(arena, result, NULL);
        size_t wide_length = 0u;
        while (wide_length <= (size_t)SPX_COMMAND_INPUT_CAPACITY_V1 &&
            argument[wide_length] != L'\0') ++wide_length;
        if (wide_length > (size_t)SPX_COMMAND_INPUT_CAPACITY_V1 ||
            wide_length > (size_t)INT_MAX) {
            return spx_language_command_finish_v1(arena, result, NULL);
        }
        int required = wide_length == 0u ? 0 : WideCharToMultiByte(
            CP_UTF8, WC_ERR_INVALID_CHARS, argument, (int)wide_length,
            NULL, 0, NULL, NULL
        );
        if (required < 0 || (wide_length != 0u && required == 0) ||
            (uint64_t)required > SPX_COMMAND_INPUT_CAPACITY_V1 - used) {
            return spx_language_command_finish_v1(arena, result, NULL);
        }
        if (required != 0 && WideCharToMultiByte(
            CP_UTF8, WC_ERR_INVALID_CHARS, argument, (int)wide_length,
            (char *)(arena + (size_t)used), required, NULL, NULL
        ) != required) {
            return spx_language_command_finish_v1(arena, result, NULL);
        }
#if defined(SPX_HTTPS_POST_OPTIONS_V1)
        if (spx_host_options) {
            int option = spx_https_process_argument_v1(
                required == 0 ? NULL : arena + (size_t)used, (uint64_t)required
            );
            if (option < 0) return spx_language_command_finish_v1(arena, result, NULL);
            if (option > 0) {
                used += (uint64_t)required;
                continue;
            }
            spx_host_options = false;
        }
#endif
        if (input.argument_count >= SPX_COMMAND_ARGUMENT_LIMIT_V1)
            return spx_language_command_finish_v1(arena, result, NULL);
        input.arguments[input.argument_count++] = (spx_str_v1){
            .data = required == 0 ? NULL : arena + (size_t)used,
            .len = (uint64_t)required
        };
        used += (uint64_t)required;
    }
#else
int main(int argc, char **argv) {
    if (signal(SIGPIPE, SIG_IGN) == SIG_ERR ||
        argc < 1 || argc > (int)SPX_LANGUAGE_COMMAND_RAW_ARGUMENT_LIMIT_V1 + 1 || argv == NULL) {
        return spx_language_command_fail_v1();
    }
    uint8_t *arena = (uint8_t *)malloc((size_t)SPX_COMMAND_INPUT_CAPACITY_V1);
    struct spx_language_command_result_v1 *result =
        (struct spx_language_command_result_v1 *)malloc(sizeof(*result));
    if (arena == NULL || result == NULL) {
        free(arena);
        free(result);
        return spx_language_command_fail_v1();
    }
    struct spx_language_command_input_v1 input = {0};
#if defined(SPX_HTTPS_POST_OPTIONS_V1)
    spx_https_process_options_reset_v1();
    bool spx_host_options = true;
#endif
    uint64_t used = UINT64_C(0);
    for (uint32_t index = UINT32_C(0); index < (uint32_t)(argc - 1); ++index) {
        const char *argument = argv[index + UINT32_C(1)];
        if (argument == NULL) return spx_language_command_finish_v1(arena, result, NULL);
        uint64_t length = UINT64_C(0);
        while (length <= SPX_COMMAND_INPUT_CAPACITY_V1 && argument[length] != '\0') ++length;
        if (length > SPX_COMMAND_INPUT_CAPACITY_V1 - used ||
            (length != UINT64_C(0) &&
             !spx_command_utf8_v1((const uint8_t *)argument, length))) {
            return spx_language_command_finish_v1(arena, result, NULL);
        }
#if defined(SPX_HTTPS_POST_OPTIONS_V1)
        if (spx_host_options) {
            int option = spx_https_process_argument_v1((const uint8_t *)argument, length);
            if (option < 0) return spx_language_command_finish_v1(arena, result, NULL);
            if (option > 0) continue;
            spx_host_options = false;
        }
#endif
        if (length != UINT64_C(0)) memcpy(arena + (size_t)used, argument, (size_t)length);
        if (input.argument_count >= SPX_COMMAND_ARGUMENT_LIMIT_V1)
            return spx_language_command_finish_v1(arena, result, NULL);
        input.arguments[input.argument_count++] = (spx_str_v1){
            .data = length == UINT64_C(0) ? NULL : arena + (size_t)used,
            .len = length
        };
        used += length;
    }
#endif
    uint64_t stdin_length = UINT64_C(0);
    if (!spx_language_command_read_stdin_v1(
        arena + (size_t)used,
        SPX_COMMAND_INPUT_CAPACITY_V1 - used,
        &stdin_length
    )) return spx_language_command_finish_v1(arena, result, NULL);
    input.stdin_snapshot = (spx_slice_u8_v1){
        .ptr = stdin_length == UINT64_C(0) ? NULL : arena + (size_t)used,
        .len = stdin_length
    };
    return spx_language_command_finish_v1(arena, result, &input);
}
#endif
"#,
    );
}
