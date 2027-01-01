//! Native process adapter for single-file command-line programs
//! (`docs/TEXT-TOOLKIT-V1.md`, "Command-line programs").
//!
//! Generated semantic functions see only the invocation context. The adapter
//! snapshots argv, and standard input when the module permits
//! `process.stdin.read`, before the root runs. The adapter of a Project stages
//! stdout and stderr in memory and writes them only after the root and its
//! cleanup settle; `native_output_stream` makes a single file publish each write
//! at once instead. `main`'s `i64`
//! result becomes the process exit status. `file_read_text` reads regular
//! files below the directory the process started in: the root descriptor is
//! opened once before the program runs, every component is opened relative to
//! its parent without following symbolic links, and the path grammar, per-file
//! bound, and aggregate budget are those of Filesystem I/O v1.

use super::COutput;
use crate::ast::Program;
use crate::diagnostic::Diagnostic;

/// Resolve source and emit a single-file command-line program
/// (`docs/TEXT-TOOLKIT-V1.md`): a process whose `main` receives argv, publishes
/// each write to stdout and stderr, reads text files below the invocation directory when it
/// permits `fs.read`, and exits with `main`'s result. A program that permits
/// only `process.stdout.write` prints that result after its output instead.
pub fn emit_c_with_source_command(program: &Program) -> Result<String, Diagnostic> {
    let resolved = crate::hir::resolve(program).map_err(super::first_backend_diagnostic)?;
    emit_resolved(program, &resolved)
}

/// [`emit_c_with_source_command`] of a source that is already verified.
pub fn emit_verified_c_with_source_command(
    source: &crate::verify::VerifiedSource,
) -> Result<String, Diagnostic> {
    let resolved =
        crate::hir::resolve_verified_source(source).map_err(super::first_backend_diagnostic)?;
    emit_resolved(source.program(), &resolved)
}

/// [`emit_verified_c_with_source_command`] for an executable of `build`, which
/// is compiled at once. A very small printing program leaves out the runtime
/// that it cannot reach; every other program gets the same C.
pub fn emit_verified_build_c_with_source_command(
    source: &crate::verify::VerifiedSource,
) -> Result<String, Diagnostic> {
    let resolved =
        crate::hir::resolve_verified_source(source).map_err(super::first_backend_diagnostic)?;
    let c = emit_resolved(source.program(), &resolved)?;
    Ok(super::native_small_command::compact(&resolved, &c).unwrap_or(c))
}

/// `resolved` is the resolution of `program`, made by the callers above.
fn emit_resolved(
    program: &Program,
    resolved: &crate::hir::ResolvedProgram,
) -> Result<String, Diagnostic> {
    crate::source_command::validate_single_file_authority(resolved)?;
    super::reject_native_rust_for_native(resolved)?;
    let labels = super::contract_labels(program, resolved);
    let profile = super::NativeOutputProfile::SourceCommand;
    let source = super::emit_hir_c_with_labels(resolved, &labels, profile, None)?;
    let source = single_file_limits(source)?;
    let source = super::native_output_stream::publish_as_written(source)?;
    super::native_clock::attach(resolved, source)
}

/// What the shared failure table prints for `semaprax.command-output.v1/1`. A
/// profile with an output limit of its own replaces the first occurrence, which
/// is the table's: the table comes before every definition of the program.
pub(super) const SHARED_MEANING: &str =
    "\"one run may write at most 65536 bytes to stdout and stderr together\"";

/// Give one emitted single-file program the profile's own input and output
/// limits (`source_command::INPUT_BYTES` and `OUTPUT_BYTES`). The runtime and
/// the adapter are those of the Project source command, which keeps the shared
/// 65,536 bytes and its exact bytes: only this route rewrites the two capacity
/// definitions and the three sentences that state a limit. The definitions and
/// the failure table stand in the runtime, ahead of any text of the program,
/// and the argument refusal in the adapter, after all of it, so a program that
/// prints the same words keeps them. The buffers the definitions size are
/// static: the staging state and the stdin snapshot of `main`. The two checks
/// of a held owned `Bytes` value get the input bound as well, because the
/// bytes of standard input are such a value; the bound of a value the program
/// makes stays the shared one.
pub(super) fn single_file_limits(source: String) -> Result<String, Diagnostic> {
    const SHARED_INPUT: &str = "#define SPX_COMMAND_INPUT_CAPACITY_V1 UINT64_C(65536)\n";
    const SHARED_OUTPUT: &str = "#define SPX_COMMAND_OUTPUT_CAPACITY_V1 UINT64_C(65536)\n";
    const SHARED_ARGUMENTS: &str =
        "\"SEMAPRAX single-file command arguments must be UTF-8 and at most 65536 bytes\\n\"";
    let missing =
        || super::backend_error("single-file command runtime has no shared limit to replace");
    let input = format!(
        "#define SPX_COMMAND_INPUT_CAPACITY_V1 UINT64_C({})\n",
        crate::source_command::INPUT_BYTES
    );
    let output = format!(
        "#define SPX_COMMAND_OUTPUT_CAPACITY_V1 UINT64_C({})\n",
        crate::source_command::OUTPUT_BYTES
    );
    if !source.contains(SHARED_INPUT) || !source.contains(SHARED_OUTPUT) {
        return Err(missing());
    }
    let mut source = source
        .replacen(SHARED_INPUT, &input, 1)
        .replacen(SHARED_OUTPUT, &output, 1)
        .replacen(
            SHARED_MEANING,
            &format!("\"{}\"", crate::source_command::OUTPUT_MEANING),
            1,
        );
    // The bytes of standard input are one owned `Bytes` value the host made, as
    // long as the input limit allows. Holding and viewing that value get the
    // input bound; making a value (`bytes_copy`, `bytes_zeroed`) keeps the
    // bound of every engine, and a copy of a longer view is refused with
    // `semaprax.byte-buffer.v1` 2 before the allocator is called.
    let owned = super::native_byte_data::OWNED_BOUND_DEFINITION_C;
    if source.contains(owned) {
        source = source.replacen(
            owned,
            &format!(
                "{owned}#define SPX_HOST_BYTES_MAX_BYTES UINT64_C({})\n",
                crate::source_command::INPUT_BYTES
            ),
            1,
        );
        for check in super::native_byte_data::HELD_BOUND_CHECKS_C {
            if !source.contains(check) {
                return Err(missing());
            }
            source = source.replacen(
                check,
                &check.replace("SPX_OWNED_BYTES_MAX_BYTES", "SPX_HOST_BYTES_MAX_BYTES"),
                1,
            );
        }
    }
    if let Some(at) = source.rfind(SHARED_ARGUMENTS) {
        let own = format!("\"{}\\n\"", crate::source_command::ARGUMENTS_REFUSAL);
        source.replace_range(at..at + SHARED_ARGUMENTS.len(), &own);
    }
    Ok(source)
}

/// Emit the argument, two-channel output, and file-text runtime.
pub(super) fn emit_runtime(output: &mut impl COutput, program: &crate::hir::ResolvedProgram) {
    if super::native_source_grants::selected(program) {
        return super::native_source_grants::emit_runtime(output, program);
    }
    super::native_host_output::emit_reporting_source_command_runtime(output);
    if appends_output(program) {
        super::native_host_output::emit_command_append_runtime(output);
    }
    super::native_command_io::emit_line_runtime(output);
    output.push_str(
        r#"static __attribute__((unused)) void spx_source_command_output_table_v1(void) {
    (void)&spx_host_command_stdout_write_v1;
    (void)&spx_host_command_stderr_write_v1;
}

struct spx_source_command_state_v1 {
    /* The language-command state is the prefix the argument and output
       helpers authenticate through `target_state`. */
    struct spx_language_command_state_v1 command;
    int file_root;
    uint64_t file_operations;
};

_Static_assert(
    offsetof(struct spx_source_command_state_v1, command) == 0,
    "language command state must be the source command prefix"
);

"#,
    );
    emit_file_runtime(output, program);
    if program
        .permits
        .iter()
        .any(|effect| effect == "network.http")
    {
        output.push_str(super::native_source_https::RUNTIME);
    }
}

pub(super) fn appends_output(program: &crate::hir::ResolvedProgram) -> bool {
    use crate::hir::{ResolvedExprKind, ResolvedHostCommandOperation as Operation};
    let instances = program.function_instances.iter().map(|item| &item.function);
    let mut pending: Vec<_> = program
        .functions
        .iter()
        .chain(instances)
        .map(|function| &function.body)
        .collect();
    while let Some(expression) = pending.pop() {
        if let ResolvedExprKind::HostCommandCall(call) = &expression.kind {
            if matches!(
                call.operation,
                Operation::StdoutAppend | Operation::StderrAppend
            ) {
                return true;
            }
        }
        crate::hir::push_resolved_expression_children_in_authored_order(expression, &mut pending);
    }
    false
}

pub(super) const FILE_SHARED_RUNTIME_C: &str = r#"#if !defined(_WIN32)
#include <errno.h>
#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>
#endif
#define SPX_SOURCE_FILE_STATUS_DOMAIN_V1 "semaprax.filesystem.v1"
#define SPX_SOURCE_FILE_TEXT_MAX_V1 UINT64_C(1048576)
#define SPX_SOURCE_FILE_OPERATIONS_MAX_V1 UINT64_C(64)
#define SPX_SOURCE_FILE_PATH_MAX_V1 UINT64_C(4096)

static spx_status_token spx_source_file_status_v1(struct spx_context *spx_ctx, uint32_t code) {
    spx_status_token token = SPX_STATUS_SUCCESS;
    if (!spx_status_record_adapter(spx_ctx, SPX_SOURCE_FILE_STATUS_DOMAIN_V1, code,
            SPX_STATUS_CLASS_ADAPTER, SPX_RETRYABILITY_FALSE, &token))
        spx_runtime_invariant_failure("filesystem status could not be recorded");
    return token;
}

#if !defined(_WIN32)
static bool spx_source_path_valid_v1(spx_str_v1 path) {
    if (path.len == UINT64_C(0) || path.len > SPX_SOURCE_FILE_PATH_MAX_V1) return false;
    uint64_t component = UINT64_C(0);
    for (uint64_t index = UINT64_C(0); index <= path.len; ++index) {
        if (index == path.len || path.data[index] == (uint8_t)'/') {
            uint64_t width = index - component;
            const uint8_t *part = path.data + component;
            if (width == UINT64_C(0) ||
                (width == UINT64_C(1) && part[0] == (uint8_t)'.') ||
                (width == UINT64_C(2) && part[0] == (uint8_t)'.' && part[1] == (uint8_t)'.'))
                return false;
            component = index + UINT64_C(1);
        } else if (path.data[index] == UINT8_C(0) || path.data[index] == (uint8_t)'\\' ||
            path.data[index] == (uint8_t)':') {
            return false;
        }
    }
    return true;
}

static uint32_t spx_source_errno_status_v1(int error) {
    if (error == ENOENT) return UINT32_C(2);
    if (error == EACCES || error == EPERM) return UINT32_C(6);
    if (error == ELOOP || error == ENOTDIR) return UINT32_C(7);
    return UINT32_C(5);
}
#endif

"#;

pub(super) const FILE_TEXT_RUNTIME_C: &str = r#"static spx_status_token spx_host_file_read_text_v1(
    struct spx_context *spx_ctx, spx_str_v1 path, char **result_out
) {
    if (spx_ctx == NULL || spx_ctx->target_state == NULL || result_out == NULL)
        spx_runtime_invariant_failure("file_read_text state is unavailable");
#if defined(_WIN32)
    (void)path;
    return spx_source_file_status_v1(spx_ctx, UINT32_C(6));
#else
    struct spx_source_command_state_v1 *state =
        (struct spx_source_command_state_v1 *)spx_ctx->target_state;
    /* An attempt counts before validation. */
    if (state->file_operations >= SPX_SOURCE_FILE_OPERATIONS_MAX_V1) {
        state->file_operations += UINT64_C(1);
        return spx_source_file_status_v1(spx_ctx, UINT32_C(4));
    }
    state->file_operations += UINT64_C(1);
    if (!spx_source_path_valid_v1(path)) return spx_source_file_status_v1(spx_ctx, UINT32_C(1));
    if (state->file_root < 0) return spx_source_file_status_v1(spx_ctx, UINT32_C(6));
    char component[SPX_SOURCE_FILE_PATH_MAX_V1 + 1u];
    int parent = dup(state->file_root);
    if (parent < 0) return spx_source_file_status_v1(spx_ctx, spx_source_errno_status_v1(errno));
    uint64_t start = UINT64_C(0);
    int file = -1;
    for (uint64_t index = UINT64_C(0); index <= path.len; ++index) {
        if (index != path.len && path.data[index] != (uint8_t)'/') continue;
        uint64_t width = index - start;
        memcpy(component, path.data + start, (size_t)width);
        component[width] = '\0';
        if (index == path.len) {
            file = openat(parent, component, O_RDONLY | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK);
        } else {
            int next = openat(parent, component,
                O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK);
            if (next < 0) {
                uint32_t code = spx_source_errno_status_v1(errno);
                (void)close(parent);
                return spx_source_file_status_v1(spx_ctx, code);
            }
            (void)close(parent);
            parent = next;
        }
        start = index + UINT64_C(1);
    }
    uint32_t code = UINT32_C(0);
    if (file < 0) code = spx_source_errno_status_v1(errno);
    (void)close(parent);
    if (code != UINT32_C(0)) return spx_source_file_status_v1(spx_ctx, code);
    struct stat metadata;
    if (fstat(file, &metadata) != 0) code = spx_source_errno_status_v1(errno);
    else if (!S_ISREG(metadata.st_mode)) code = UINT32_C(7);
    uint8_t *buffer = NULL;
    uint64_t length = UINT64_C(0);
    if (code == UINT32_C(0)) {
        buffer = (uint8_t *)malloc((size_t)SPX_SOURCE_FILE_TEXT_MAX_V1 + 1u);
        if (buffer == NULL) code = UINT32_C(5);
    }
    while (code == UINT32_C(0)) {
        ssize_t count = read(file, buffer + (size_t)length,
            (size_t)(SPX_SOURCE_FILE_TEXT_MAX_V1 + UINT64_C(1) - length));
        if (count < 0) {
            if (errno == EINTR) continue;
            code = UINT32_C(5);
        } else if (count == 0) {
            break;
        } else {
            length += (uint64_t)count;
            if (length > SPX_SOURCE_FILE_TEXT_MAX_V1) code = UINT32_C(4);
        }
    }
    (void)close(file);
    if (code != UINT32_C(0)) {
        free(buffer);
        return spx_source_file_status_v1(spx_ctx, code);
    }
    if (!spx_utf8_within_v1(length == UINT64_C(0) ? NULL : buffer, length, SPX_SOURCE_FILE_TEXT_MAX_V1)) {
        free(buffer);
        return spx_text_failure_v1(spx_ctx, UINT32_C(3));
    }
    *result_out = spx_string_from_literal((const char *)buffer, length);
    free(buffer);
    return *result_out == NULL ? spx_string_memory_failure_v1(spx_ctx) : SPX_STATUS_SUCCESS;
#endif
}

"#;

/// `file_status`: the open-and-`fstat` half of `file_read_text`, with the same
/// path grammar, walk below the file root and classification. Its answer is a
/// value, so it records no status. It is one file operation and answers 4 when
/// the read after it would be one too many.
pub(super) const FILE_STATUS_RUNTIME_C: &str = r#"static int64_t spx_host_file_status_v1(struct spx_context *spx_ctx, spx_str_v1 path) {
    if (spx_ctx == NULL || spx_ctx->target_state == NULL)
        spx_runtime_invariant_failure("file_status state is unavailable");
    /* Only the read records a status; name its helper so it is never unused. */
    (void)&spx_source_file_status_v1;
#if defined(_WIN32)
    (void)path;
    return INT64_C(6);
#else
    struct spx_source_command_state_v1 *state =
        (struct spx_source_command_state_v1 *)spx_ctx->target_state;
    if (state->file_operations < UINT64_MAX) state->file_operations += UINT64_C(1);
    if (state->file_operations >= SPX_SOURCE_FILE_OPERATIONS_MAX_V1) return INT64_C(4);
    if (!spx_source_path_valid_v1(path)) return INT64_C(1);
    if (state->file_root < 0) return INT64_C(6);
    char component[SPX_SOURCE_FILE_PATH_MAX_V1 + 1u];
    int parent = dup(state->file_root);
    if (parent < 0) return (int64_t)spx_source_errno_status_v1(errno);
    uint64_t start = UINT64_C(0);
    int file = -1;
    for (uint64_t index = UINT64_C(0); index <= path.len; ++index) {
        if (index != path.len && path.data[index] != (uint8_t)'/') continue;
        uint64_t width = index - start;
        memcpy(component, path.data + start, (size_t)width);
        component[width] = '\0';
        if (index == path.len) {
            file = openat(parent, component, O_RDONLY | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK);
        } else {
            int next = openat(parent, component,
                O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK);
            if (next < 0) {
                uint32_t code = spx_source_errno_status_v1(errno);
                (void)close(parent);
                return (int64_t)code;
            }
            (void)close(parent);
            parent = next;
        }
        start = index + UINT64_C(1);
    }
    uint32_t code = UINT32_C(0);
    if (file < 0) code = spx_source_errno_status_v1(errno);
    (void)close(parent);
    if (code != UINT32_C(0)) return (int64_t)code;
    struct stat metadata;
    if (fstat(file, &metadata) != 0) code = spx_source_errno_status_v1(errno);
    else if (!S_ISREG(metadata.st_mode)) code = UINT32_C(7);
    else if (metadata.st_size < 0 || (uint64_t)metadata.st_size > SPX_SOURCE_FILE_TEXT_MAX_V1)
        code = UINT32_C(4);
    (void)close(file);
    return (int64_t)code;
#endif
}

"#;

/// The file runtime of a single-file command: the shared path grammar and
/// status helpers, then only the operations `program` reaches, so a program
/// that only reads text keeps its exact bytes.
pub(super) fn emit_file_runtime(output: &mut impl COutput, program: &crate::hir::ResolvedProgram) {
    use crate::string_ops::{program_uses_op, StringOp};
    let reads = program_uses_op(program, StringOp::FileReadText);
    let asks = program_uses_op(program, StringOp::FileStatus);
    if reads || asks {
        output.push_str(FILE_SHARED_RUNTIME_C);
    }
    if reads {
        output.push_str(FILE_TEXT_RUNTIME_C);
    }
    if asks {
        output.push_str(FILE_STATUS_RUNTIME_C);
    }
}

/// Standard input of a program that permits `process.stdin.read`: read whole
/// before the root runs, within the bytes the arguments left of the shared
/// input capacity. `stdin_read` copies it out once.
pub(super) const STDIN_SNAPSHOT_C: &str = r#"    static uint8_t spx_source_command_stdin_v1[SPX_COMMAND_INPUT_CAPACITY_V1 + UINT64_C(1)];
    uint64_t stdin_length = UINT64_C(0);
#if defined(_WIN32)
    if (_setmode(_fileno(stdin), _O_BINARY) == -1)
        return spx_source_command_usage_v1("{refusal}\n");
#endif
    while (stdin_length <= SPX_COMMAND_INPUT_CAPACITY_V1) {
        size_t count = fread(spx_source_command_stdin_v1 + (size_t)stdin_length, sizeof(uint8_t),
            (size_t)(SPX_COMMAND_INPUT_CAPACITY_V1 + UINT64_C(1) - stdin_length), stdin);
        stdin_length += (uint64_t)count;
        if (count == 0u) break;
    }
    if (ferror(stdin) != 0 || stdin_length > SPX_COMMAND_INPUT_CAPACITY_V1 - total)
        return spx_source_command_usage_v1("{refusal}\n");
    input.stdin_snapshot = (spx_slice_u8_v1){
        .ptr = stdin_length == UINT64_C(0) ? NULL : spx_source_command_stdin_v1,
        .len = stdin_length
    };
"#;

/// Emit the process `main`: snapshot argv, run the root, settle, then publish
/// stderr and stdout and exit with the root's result.
pub(super) fn emit_process_adapter(
    output: &mut impl COutput,
    root_symbol: &str,
    program: &crate::hir::ResolvedProgram,
) {
    if super::native_source_grants::selected(program) {
        return super::native_source_grants::emit_process_adapter(output, root_symbol, program);
    }
    // Line and column of `main`, as the interpreter's SPX-F116 gives them.
    let main_at = program
        .functions
        .iter()
        .find(|function| function.id == program.entrypoint)
        .map_or_else(String::new, |main| {
            format!(
                " (`main` at line {}, column {})",
                main.span.line, main.span.column
            )
        });
    let file_root = if program
        .permits
        .iter()
        .any(|effect| effect == "network.http")
    {
        "-1"
    } else {
        "open(\".\", O_RDONLY | O_DIRECTORY | O_CLOEXEC)"
    };
    let exit_help = crate::source_command::EXIT_STATUS_HELP;
    let stdin_snapshot = if crate::source_command::reads_stdin(&program.permits) {
        STDIN_SNAPSHOT_C.replace("{refusal}", crate::source_command::STDIN_REFUSAL)
    } else {
        String::new()
    };
    writeln!(
        output,
        r#"#if defined(_WIN32)
#include <fcntl.h>
#include <io.h>
#include <windows.h>
#else
#include <fcntl.h>
#include <signal.h>
#include <unistd.h>
#endif

static int spx_source_command_usage_v1(const char *message) {{
    (void)fputs(message, stderr);
    (void)fflush(stderr);
    return 2;
}}

static bool spx_source_command_flush_v1(FILE *stream, const uint8_t *bytes, uint64_t length) {{
    if (length != UINT64_C(0) &&
        fwrite(bytes, sizeof(uint8_t), (size_t)length, stream) != (size_t)length) return false;
    return fflush(stream) == 0;
}}

#ifndef SPX_NO_ENTRY_WRAPPER
#if defined(_WIN32)
int wmain(int argc, wchar_t **argv) {{
    static char utf8[SPX_COMMAND_INPUT_CAPACITY_V1];
#else
int main(int argc, char **argv) {{
#endif
    static struct spx_source_command_state_v1 state;
    struct spx_language_command_input_v1 input = {{0}};
#if defined(_WIN32)
    if (_setmode(_fileno(stdout), _O_BINARY) == -1 || _setmode(_fileno(stderr), _O_BINARY) == -1)
        return spx_source_command_usage_v1("SEMAPRAX single-file command: cannot select binary output\n");
#else
    (void)signal(SIGPIPE, SIG_IGN);
#endif
    if (argc < 1 || argv == NULL || argc - 1 > (int)SPX_COMMAND_ARGUMENT_LIMIT_V1)
        return spx_source_command_usage_v1("SEMAPRAX single-file command accepts at most 16 arguments\n");
    uint64_t total = UINT64_C(0);
    for (int index = 1; index < argc; ++index) {{
#if defined(_WIN32)
        const wchar_t *wide = argv[index];
        const char *argument = NULL;
        uint64_t length = UINT64_C(0);
        if (wide != NULL) {{
            size_t units = 0;
            while (units <= SPX_COMMAND_INPUT_CAPACITY_V1 && wide[units] != L'\0') ++units;
            if (units == 0) {{
                argument = "";
            }} else if (units <= SPX_COMMAND_INPUT_CAPACITY_V1 && total < SPX_COMMAND_INPUT_CAPACITY_V1) {{
                int written = WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, wide, (int)units,
                    utf8 + (size_t)total, (int)(SPX_COMMAND_INPUT_CAPACITY_V1 - total), NULL, NULL);
                if (written > 0) {{
                    argument = utf8 + (size_t)total;
                    length = (uint64_t)written;
                }}
            }}
        }}
#else
        const char *argument = argv[index];
        uint64_t length = UINT64_C(0);
        while (argument != NULL && length <= SPX_COMMAND_INPUT_CAPACITY_V1 && argument[length] != '\0') ++length;
#endif
        if (argument == NULL || length > SPX_COMMAND_INPUT_CAPACITY_V1 - total ||
            !spx_command_utf8_v1(length == UINT64_C(0) ? NULL : (const uint8_t *)argument, length))
            return spx_source_command_usage_v1("SEMAPRAX single-file command arguments must be UTF-8 and at most 65536 bytes\n");
        input.arguments[input.argument_count++] = (spx_str_v1){{
            .data = length == UINT64_C(0) ? NULL : (const uint8_t *)argument, .len = length
        }};
        total += length;
    }}
{stdin_snapshot}    if (!spx_language_command_input_is_valid_v1(&input))
        return spx_source_command_usage_v1("SEMAPRAX single-file command arguments are invalid\n");
    state.command.input = &input;
#if defined(_WIN32)
    state.file_root = -1;
#else
    state.file_root = {file_root};
#endif
    struct spx_status_entry spx_status_entries[UINT32_C(1)];
    struct spx_context spx_ctx = {{0}};
    if (!spx_context_init(&spx_ctx, UINT64_C(1), spx_status_entries, UINT32_C(1), NULL, NULL, &state)) {{
        fputs("SEMAPRAX native runtime invariant failure: context initialization\n", stderr);
        return 72;
    }}
    int64_t result = INT64_C(0);
    spx_status_token status = {root_symbol}(&spx_ctx, &result);
#if !defined(_WIN32)
    if (state.file_root >= 0) (void)close(state.file_root);
#endif
    if (status != SPX_STATUS_SUCCESS) {{
        (void)spx_public_failure(&spx_ctx, status);
        spx_source_command_unpublished_v1(&state.command.output);
        spx_source_command_help_v1();
        return 1;
    }}
    if (result < INT64_C(0) || result > INT64_C(255)) {{
        fprintf(stderr, "SEMAPRAX single-file command: main returned %lld, outside the exit status range 0..=255{main_at}\n  help: {exit_help}\n", (long long)result);
        spx_source_command_unpublished_v1(&state.command.output);
        return 1;
    }}
    if (!spx_source_command_flush_v1(stderr, state.command.output.stderr_bytes, state.command.output.stderr_length) ||
        !spx_source_command_flush_v1(stdout, state.command.output.stdout_bytes, state.command.output.stdout_length))
        return 1;
    return (int)result;
}}
#endif"#
    )
    .expect("writing the native source command adapter cannot fail");
}
