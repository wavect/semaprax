//! Native programs that run one test on the inputs it declares
//! (`docs/PROJECT-TEST-CASES-V1.md`, "Declared inputs").
//!
//! The declared files, environment, stdin and arguments are constants of the
//! generated program. Its runtime has no call that opens a file or reads the
//! process environment, stdin or argv. `main` prints a report of the result,
//! the staged output and the written files; `crate::declared_inputs` reads it.

use std::collections::HashMap;

use super::{COutput, NativeOutputProfile};
use crate::declared_inputs::{DeclaredInputs, MAX_FILES};
use crate::diagnostic::Diagnostic;
use crate::hir::ResolvedProgram;

/// The state's first member is the environment command's, whose own first
/// member is the command state the argument and output helpers read.
pub(super) fn emit_runtime(output: &mut impl COutput, program: &ResolvedProgram) {
    super::native_host_output::emit_source_command_runtime(output);
    if super::native_source_command::appends_output(program) {
        super::native_host_output::emit_command_append_runtime(output);
    }
    super::native_command_io::emit_line_runtime(output);
    super::native_emit::environment_io::emit_operations(output);
    // Every write is one of at most `MAX_OPERATIONS` file operations.
    let slots = MAX_FILES + crate::filesystem_provider::MAX_OPERATIONS;
    writeln!(output, "#define SPX_DECLARED_SLOTS_V1 UINT32_C({slots})")
        .expect("writing the slot count cannot fail");
    output.push_str(FILES_C);
    if crate::string_ops::program_uses_op(program, crate::string_ops::StringOp::FileReadText) {
        output.push_str(FILE_TEXT_C);
    }
    if crate::string_ops::program_uses_op(program, crate::string_ops::StringOp::FileStatus) {
        output.push_str(FILE_STATUS_C);
    }
}

const FILES_C: &str = r#"
struct spx_declared_file_v1 {
    const uint8_t *path;
    uint64_t path_length;
    const uint8_t *bytes;
    uint64_t length;
    bool written;
};

struct spx_declared_state_v1 {
    struct spx_environment_command_state_v1 environment;
    struct spx_declared_file_v1 files[SPX_DECLARED_SLOTS_V1];
    uint32_t file_count;
    uint64_t operations;
    uint64_t reserved;
    bool undeclared;
    uint64_t undeclared_length;
    uint8_t undeclared_path[4096];
};
_Static_assert(offsetof(struct spx_declared_state_v1, environment) == 0,
    "the environment command state must be the declared-input prefix");

static __attribute__((unused)) void spx_declared_table_v1(void) {
    (void)&spx_host_command_stdout_write_v1;
    (void)&spx_host_command_stderr_write_v1;
}

static __attribute__((unused)) spx_status_token spx_declared_status_v1(struct spx_context *ctx, uint32_t code) {
    spx_status_token token = SPX_STATUS_SUCCESS;
    if (!spx_status_record_adapter(ctx, "semaprax.filesystem.v1", code,
            SPX_STATUS_CLASS_ADAPTER, SPX_RETRYABILITY_FALSE, &token))
        spx_runtime_invariant_failure("filesystem status could not be recorded");
    return token;
}

static struct spx_declared_state_v1 *spx_declared_state_of_v1(struct spx_context *ctx) {
    (void)spx_command_state_v1(ctx);
    return (struct spx_declared_state_v1 *)ctx->target_state;
}

/* The operation and byte budget, then the path grammar, of Filesystem I/O v1. */
static __attribute__((unused)) uint32_t spx_declared_admit_v1(
    struct spx_declared_state_v1 *state, uint64_t count,
    const uint8_t *path, uint64_t storage, uint64_t length
) {
    if (state->operations >= UINT64_C(64) || count > UINT64_C(1048576) - state->reserved)
        return UINT32_C(4);
    state->operations += UINT64_C(1);
    state->reserved += count;
    if (length > storage || length == UINT64_C(0) || length > UINT64_C(4096)) return UINT32_C(1);
    uint64_t start = UINT64_C(0);
    for (uint64_t index = UINT64_C(0); index <= length; ++index) {
        if (index == length || path[index] == (uint8_t)'/') {
            uint64_t width = index - start;
            const uint8_t *part = path + start;
            if (width == UINT64_C(0) ||
                (width == UINT64_C(1) && part[0] == (uint8_t)'.') ||
                (width == UINT64_C(2) && part[0] == (uint8_t)'.' && part[1] == (uint8_t)'.'))
                return UINT32_C(1);
            start = index + UINT64_C(1);
        } else if (path[index] == UINT8_C(0) || path[index] == (uint8_t)'\\' ||
            path[index] == (uint8_t)':') {
            return UINT32_C(1);
        }
    }
    return UINT32_C(0);
}

static __attribute__((unused)) struct spx_declared_file_v1 *spx_declared_find_v1(
    struct spx_declared_state_v1 *state, const uint8_t *path, uint64_t length
) {
    for (uint32_t index = UINT32_C(0); index < state->file_count; ++index) {
        struct spx_declared_file_v1 *file = &state->files[index];
        if (file->path_length == length && memcmp(file->path, path, (size_t)length) == 0) return file;
    }
    return NULL;
}

static __attribute__((unused)) uint32_t spx_declared_read_v1(
    struct spx_declared_state_v1 *state, const uint8_t *path, uint64_t length,
    uint64_t max, const struct spx_declared_file_v1 **out
) {
    if (max > UINT64_C(65536)) return UINT32_C(4);
    *out = spx_declared_find_v1(state, path, length);
    if (*out == NULL) {
        state->undeclared = true;
        state->undeclared_length = length;
        memcpy(state->undeclared_path, path, (size_t)length);
        return UINT32_C(2);
    }
    return (*out)->length > max ? UINT32_C(4) : UINT32_C(0);
}

/* NULL for no bytes, and for some without memory. */
static __attribute__((unused)) uint8_t *spx_declared_copy_v1(const uint8_t *bytes, uint64_t length) {
    if (length == UINT64_C(0)) return NULL;
    uint8_t *copy = (uint8_t *)malloc((size_t)length);
    if (copy != NULL) memcpy(copy, bytes, (size_t)length);
    return copy;
}

static __attribute__((unused)) spx_status_token spx_host_file_read_v1(
    struct spx_context *ctx, spx_slice_u8_v1 path, uint64_t path_length, uint64_t max, spx_bytes_v1 *out
) {
    if (out == NULL) spx_runtime_invariant_failure("file_read result slot is unavailable");
    *out = (spx_bytes_v1){ .ptr = NULL, .len = UINT64_C(0) };
    struct spx_declared_state_v1 *state = spx_declared_state_of_v1(ctx);
    const struct spx_declared_file_v1 *file = NULL;
    uint32_t code = spx_declared_admit_v1(state, max, path.ptr, path.len, path_length);
    if (code == UINT32_C(0)) code = spx_declared_read_v1(state, path.ptr, path_length, max, &file);
    if (code != UINT32_C(0)) return spx_declared_status_v1(ctx, code);
    out->ptr = spx_declared_copy_v1(file->bytes, file->length);
    if (out->ptr == NULL && file->length != UINT64_C(0)) return spx_string_memory_failure_v1(ctx);
    out->len = file->length;
    return SPX_STATUS_SUCCESS;
}

static __attribute__((unused)) spx_status_token spx_declared_write_v1(
    struct spx_context *ctx, spx_slice_u8_v1 path, uint64_t path_length,
    spx_slice_u8_v1 data, uint64_t length, bool replace, uint64_t *out
) {
    if (out == NULL) spx_runtime_invariant_failure("file write result slot is unavailable");
    *out = UINT64_C(0);
    struct spx_declared_state_v1 *state = spx_declared_state_of_v1(ctx);
    uint32_t code = spx_declared_admit_v1(state, length, path.ptr, path.len, path_length);
    if (code != UINT32_C(0)) return spx_declared_status_v1(ctx, code);
    if (length > UINT64_C(65536) || length > data.len) return spx_declared_status_v1(ctx, UINT32_C(4));
    struct spx_declared_file_v1 *file = spx_declared_find_v1(state, path.ptr, path_length);
    if (file != NULL && !replace) return spx_declared_status_v1(ctx, UINT32_C(3));
    uint64_t total = length;
    for (uint32_t index = UINT32_C(0); index < state->file_count; ++index)
        if (&state->files[index] != file) total += state->files[index].length;
    if (total > UINT64_C(1048576)) return spx_declared_status_v1(ctx, UINT32_C(4));
    uint8_t *bytes = spx_declared_copy_v1(data.ptr, length);
    if (bytes == NULL && length != UINT64_C(0)) return spx_string_memory_failure_v1(ctx);
    if (file == NULL) {
        if (state->file_count >= SPX_DECLARED_SLOTS_V1)
            spx_runtime_invariant_failure("declared file slots are exhausted");
        uint8_t *name = spx_declared_copy_v1(path.ptr, path_length);
        if (name == NULL) {
            free(bytes);
            return spx_string_memory_failure_v1(ctx);
        }
        file = &state->files[state->file_count++];
        file->path = name;
        file->path_length = path_length;
    }
    /* A replaced buffer lives until the process ends. */
    file->bytes = bytes;
    file->length = length;
    file->written = true;
    *out = length;
    return SPX_STATUS_SUCCESS;
}

static __attribute__((unused)) spx_status_token spx_host_file_write_new_v1(
    struct spx_context *ctx, spx_slice_u8_v1 path, uint64_t path_length,
    spx_slice_u8_v1 data, uint64_t length, uint64_t *out
) {
    return spx_declared_write_v1(ctx, path, path_length, data, length, false, out);
}

static __attribute__((unused)) spx_status_token spx_host_file_write_atomic_v2(
    struct spx_context *ctx, spx_slice_u8_v1 path, uint64_t path_length,
    spx_slice_u8_v1 data, uint64_t length, uint64_t *out
) {
    return spx_declared_write_v1(ctx, path, path_length, data, length, true, out);
}

"#;

const FILE_TEXT_C: &str = r#"static __attribute__((unused)) spx_status_token spx_host_file_read_text_v1(
    struct spx_context *ctx, spx_str_v1 path, char **out
) {
    if (out == NULL) spx_runtime_invariant_failure("file_read_text result slot is unavailable");
    struct spx_declared_state_v1 *state = spx_declared_state_of_v1(ctx);
    const struct spx_declared_file_v1 *file = NULL;
    uint32_t code = spx_declared_admit_v1(state, UINT64_C(0), path.data, path.len, path.len);
    if (code == UINT32_C(0)) code = spx_declared_read_v1(state, path.data, path.len, UINT64_C(65536), &file);
    if (code != UINT32_C(0)) return spx_declared_status_v1(ctx, code);
    if (!spx_command_utf8_v1(file->bytes, file->length)) return spx_text_failure_v1(ctx, UINT32_C(3));
    *out = spx_string_from_literal(file->length == UINT64_C(0) ? "" : (const char *)file->bytes, file->length);
    return *out == NULL ? spx_string_memory_failure_v1(ctx) : SPX_STATUS_SUCCESS;
}

"#;

/// `file_status` on declared files: the count and the answer of the read it
/// stands for, as a value. It is 4 when that read would be one too many.
const FILE_STATUS_C: &str = r#"static __attribute__((unused)) int64_t spx_host_file_status_v1(
    struct spx_context *ctx, spx_str_v1 path
) {
    struct spx_declared_state_v1 *state = spx_declared_state_of_v1(ctx);
    const struct spx_declared_file_v1 *file = NULL;
    if (state->operations >= UINT64_C(63)) {
        if (state->operations < UINT64_C(64)) state->operations += UINT64_C(1);
        return INT64_C(4);
    }
    uint32_t code = spx_declared_admit_v1(state, UINT64_C(0), path.data, path.len, path.len);
    if (code == UINT32_C(0)) code = spx_declared_read_v1(state, path.data, path.len, UINT64_C(65536), &file);
    return (int64_t)code;
}

"#;

/// `static` lets the test's own function keep its generated name.
pub(super) fn emit_root(output: &mut impl COutput, root_symbol: &str) {
    writeln!(
        output,
        "static spx_status_token spx_declared_root_v1(struct spx_context *ctx, int64_t *out) {{\n    return {root_symbol}(ctx, out);\n}}\n"
    )
    .expect("writing the test root cannot fail");
}

/// Emit `program`, whose entry point is the test, with `inputs` as constants.
pub(crate) fn emit_hir_c_with_declared_inputs(
    program: &ResolvedProgram,
    inputs: &DeclaredInputs,
) -> Result<String, Diagnostic> {
    super::reject_native_rust_for_native(program)?;
    let mut c = super::emit_hir_c_with_labels(
        program,
        &HashMap::new(),
        NativeOutputProfile::DeclaredInputs,
        None,
    )?;
    let mut texts = Texts::default();
    let files: Vec<String> = inputs
        .files
        .iter()
        .map(|(path, text)| {
            let (path_bytes, path_length) = texts.add(path);
            let (bytes, length) = texts.add(text);
            format!(
                "    state.files[state.file_count++] = (struct spx_declared_file_v1){{ {path_bytes}, {path_length}, {bytes}, {length}, false }};\n"
            )
        })
        .collect();
    let environment: Vec<String> = inputs
        .environment
        .iter()
        .map(|(name, value)| {
            let (name_bytes, name_length) = texts.add(name);
            let (value_bytes, value_length) = texts.add(value);
            format!(
                "    environment.entries[environment.count++] = (struct spx_environment_entry_v1){{ {{ {name_bytes}, {name_length} }}, {{ {value_bytes}, {value_length} }} }};\n"
            )
        })
        .collect();
    let arguments: Vec<String> = inputs
        .arguments
        .iter()
        .flatten()
        .map(|value| {
            let (bytes, length) = texts.add(value);
            format!(
                "    input.arguments[input.argument_count++] = (spx_str_v1){{ {bytes}, {length} }};\n"
            )
        })
        .collect();
    let (stdin, stdin_length) = texts.add(inputs.stdin.as_deref().unwrap_or_default());
    c.push_str(&texts.definitions);
    c.push_str(REPORT_C);
    for line in files.iter().chain(&environment).chain(&arguments) {
        c.push_str(line);
    }
    c.push_str(&format!(
        "    input.stdin_snapshot = (spx_slice_u8_v1){{ {stdin}, {stdin_length} }};\n"
    ));
    c.push_str(MAIN_C);
    super::native_clock::attach_declared(program, c, inputs.clock_ms)
}

/// Declared text as C byte arrays. An empty text is a null pointer.
#[derive(Default)]
struct Texts {
    definitions: String,
    count: usize,
}

impl Texts {
    fn add(&mut self, text: &str) -> (String, String) {
        if text.is_empty() {
            return ("NULL".to_owned(), "UINT64_C(0)".to_owned());
        }
        let name = format!("spx_declared_text_{}", self.count);
        self.count += 1;
        let bytes: Vec<String> = text.bytes().map(|byte| byte.to_string()).collect();
        self.definitions.push_str(&format!(
            "static const uint8_t {name}[] = {{{}}};\n",
            bytes.join(",")
        ));
        (name, format!("UINT64_C({})", text.len()))
    }
}

const REPORT_C: &str = r#"
static void spx_declared_hex_v1(const uint8_t *bytes, uint64_t length) {
    fputs(" x", stdout);
    for (uint64_t index = UINT64_C(0); index < length; ++index) printf("%02x", (unsigned)bytes[index]);
}

int main(void) {
    static struct spx_declared_state_v1 state;
    static struct spx_environment_snapshot_v1 environment;
    static struct spx_language_command_input_v1 input;
"#;

const MAIN_C: &str = r#"    if (!spx_environment_input_is_valid_v1(&input, &environment)) {
        fputs("SEMAPRAX test: the declared inputs are invalid\n", stderr);
        return 72;
    }
    state.environment.command.input = &input;
    state.environment.environment = &environment;
    struct spx_status_entry spx_status_entries[UINT32_C(1)];
    struct spx_context spx_ctx = {0};
    if (!spx_context_init(&spx_ctx, UINT64_C(1), spx_status_entries, UINT32_C(1), NULL, NULL, &state)) {
        fputs("SEMAPRAX native runtime invariant failure: context initialization\n", stderr);
        return 72;
    }
    int64_t result = INT64_C(0);
    spx_status_token status = spx_declared_root_v1(&spx_ctx, &result);
    if (status != SPX_STATUS_SUCCESS) {
        if (state.undeclared) {
            fputs("undeclared", stdout);
            spx_declared_hex_v1(state.undeclared_path, state.undeclared_length);
            fputs("\n", stdout);
        } else {
            const struct spx_normalized_status *failure = spx_status_resolve(&spx_ctx, status);
            printf("failed %s %u\n", failure->domain_id, (unsigned)failure->code);
        }
    } else {
        printf("returned %lld\n", (long long)result);
        for (uint32_t index = UINT32_C(0); index < state.file_count; ++index) {
            if (!state.files[index].written) continue;
            fputs("file", stdout);
            spx_declared_hex_v1(state.files[index].path, state.files[index].path_length);
            spx_declared_hex_v1(state.files[index].bytes, state.files[index].length);
            fputs("\n", stdout);
        }
    }
    /* After a failure the reader reports these as unpublished. */
    const struct spx_command_output_staging_v1 *staged = &state.environment.command.output;
    fputs("stdout", stdout);
    spx_declared_hex_v1(staged->stdout_bytes, staged->stdout_length);
    fputs("\nstderr", stdout);
    spx_declared_hex_v1(staged->stderr_bytes, staged->stderr_length);
    fputs("\nend\n", stdout);
    return fflush(stdout) == 0 ? 0 : 1;
}
"#;
