//! Native process adapter for a single-file command-line program whose run
//! grants directories or variables by flag (`crate::source_grants`,
//! `docs/TEXT-TOOLKIT-V1.md`, "Flags that grant").
//!
//! The program takes `--allow-read <dir>`, `--allow-write <dir>` and
//! `--allow-env NAME` before its own arguments, with a `--` after the last of
//! them. Whether the module permits each effect is a constant of the program:
//! a flag never adds a permit. Each directory is opened once before the root
//! runs. A path of the program that begins with the text of a directory and a
//! `/` is walked below that descriptor, each part opened below its parent
//! without following a symbolic link. Writing a whole file is create-new, or
//! a temporary file that is renamed over the name; the checks and their order
//! are those of `interpreter::filesystem` over `ScopedFileProvider`. The
//! environment the program sees is a snapshot of the named variables only.
//!
//! This runtime is chosen for a module that permits `fs.write` or
//! `process.environment.read`, and for `run --native` with a flag. Every
//! other single file keeps the bytes of `native_source_command`.

use std::cell::Cell;

use super::native_source_command as plain;
use super::COutput;
use crate::ast::Program;
use crate::diagnostic::Diagnostic;
use crate::hir::{ResolvedExprKind, ResolvedHostCommandOperation as Operation, ResolvedProgram};
use crate::source_grants as grants;

thread_local! {
    /// Set while a program is emitted for a run with a flag.
    static WITH_FLAGS: Cell<bool> = const { Cell::new(false) };
}

/// The C that a native build of `program` publishes: its permits select the
/// runtime with flags, the command runtime or [`super::emit_c`].
pub fn emit_c_for_build(program: &Program) -> Result<String, Diagnostic> {
    if grants::selects(&program.permits) {
        emit_c_with_source_grants(program)
    } else if crate::source_command::runs_as_command(&program.permits) {
        plain::emit_c_with_source_command(program)
    } else {
        super::emit_c(program)
    }
}

/// Resolve source and emit a single-file command-line program that takes the
/// flags that grant.
pub fn emit_c_with_source_grants(program: &Program) -> Result<String, Diagnostic> {
    let resolved = crate::hir::resolve(program).map_err(super::first_backend_diagnostic)?;
    crate::source_command::validate_granted_authority(&resolved)?;
    if crate::random_ops::permitted(&resolved.permits) {
        return Err(Diagnostic::io(
            "SPX-B103",
            crate::random_ops::NATIVE_REFUSAL,
        ));
    }
    super::reject_native_rust_for_native(&resolved)?;
    let labels = super::contract_labels(program, &resolved);
    let profile = super::NativeOutputProfile::SourceCommand;
    WITH_FLAGS.with(|flags| flags.set(true));
    let source = super::emit_hir_c_with_labels(&resolved, &labels, profile, None);
    WITH_FLAGS.with(|flags| flags.set(false));
    let source = plain::single_file_limits(source?)?;
    // Each write is published when it is made, as in every single file.
    let source = super::native_output_stream::publish_as_written(source)?;
    super::native_clock::attach(&resolved, source)
}

/// Whether `program` is emitted with this runtime.
pub(super) fn selected(program: &ResolvedProgram) -> bool {
    WITH_FLAGS.with(|flags| flags.get()) || grants::selects(&program.permits)
}

fn permits(program: &ResolvedProgram, effect: &str) -> bool {
    program.permits.iter().any(|permit| permit == effect)
}

fn reads_environment(program: &ResolvedProgram) -> bool {
    permits(program, crate::environment_ops::EFFECT)
}

fn writes_files(program: &ResolvedProgram) -> bool {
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
                Operation::FileWriteNew | Operation::FileWriteAtomic
            ) {
                return true;
            }
        }
        crate::hir::push_resolved_expression_children_in_authored_order(expression, &mut pending);
    }
    false
}

const OUTPUT_TABLE_C: &str = r#"static __attribute__((unused)) void spx_source_command_output_table_v1(void) {
    (void)&spx_host_command_stdout_write_v1;
    (void)&spx_host_command_stderr_write_v1;
}

"#;

const STATE_C: &str = r#"#define SPX_SOURCE_GRANT_LIMIT_V1 UINT32_C(8)
#define SPX_SOURCE_NAME_LIMIT_V1 UINT32_C(64)
#define SPX_SOURCE_GRANT_TEXT_MAX_V1 4096u
struct spx_source_grant_v1 {
    const char *text;
    uint64_t length;
    int root;
    bool write;
};

struct spx_source_command_state_v1 {
@PREFIX@    int file_root;
    uint64_t file_operations;
    uint64_t file_reserved;
    struct spx_source_grant_v1 grants[SPX_SOURCE_GRANT_LIMIT_V1];
    uint32_t grant_count;
};

_Static_assert(
    offsetof(struct spx_source_command_state_v1, @FIRST@) == 0,
    "language command state must be the source command prefix"
);
"#;

/// The first member of the state: the command state that the argument and
/// output helpers read through `target_state`, alone or as the first member
/// of the environment command state that the snapshot helpers read.
const STATE_COMMAND_C: &str = "    struct spx_language_command_state_v1 command;\n";
const STATE_ENVIRONMENT_C: &str = "    struct spx_environment_command_state_v1 environment;\n";

/// The directory of a flag for a path, and the root and rest of a path.
const ROUTE_C: &str = r#"
#define SPX_SOURCE_FILE_TOTAL_MAX_V1 UINT64_C(1048576)
#define SPX_SOURCE_FILE_WRITE_MAX_V1 UINT64_C(65536)

/* The first directory of a flag whose text and a `/` begin `path`, of the
   kind asked for unless `any`; `*rest` is then the path below it. */
static int spx_source_grant_for_v1(
    const struct spx_source_command_state_v1 *state, spx_str_v1 path, bool write,
    spx_str_v1 *rest, bool any
) {
    for (uint32_t index = UINT32_C(0); index < state->grant_count; ++index) {
        const struct spx_source_grant_v1 *grant = &state->grants[index];
        if (!any && grant->write != write) continue;
        if (path.len <= grant->length || path.data[grant->length] != (uint8_t)'/') continue;
        if (grant->length != UINT64_C(0) &&
            memcmp(path.data, grant->text, (size_t)grant->length) != 0) continue;
        if (rest != NULL)
            *rest = (spx_str_v1){
                .data = path.data + grant->length + UINT64_C(1),
                .len = path.len - grant->length - UINT64_C(1)
            };
        return (int)index;
    }
    return -1;
}

/* A path in a directory of a flag, or one of the path grammar. */
static __attribute__((unused)) bool spx_source_path_admitted_v1(
    const struct spx_source_command_state_v1 *state, spx_str_v1 path
) {
    return spx_source_grant_for_v1(state, path, false, NULL, true) >= 0 ||
        spx_source_path_valid_v1(path);
}

/* Zero with the descriptor to walk from and the path below it, or the
   `semaprax.filesystem.v1` code. Nothing is written below the current
   directory. */
static __attribute__((unused)) uint32_t spx_source_route_v1(
    const struct spx_source_command_state_v1 *state, spx_str_v1 path, bool write,
    int *root, spx_str_v1 *rest
) {
    spx_str_v1 below = path;
    int found = spx_source_grant_for_v1(state, path, write, &below, false);
    if (found >= 0) {
        if (!spx_source_path_valid_v1(below)) return UINT32_C(1);
        *root = state->grants[found].root;
        *rest = below;
        return UINT32_C(0);
    }
    if (!spx_source_path_valid_v1(path)) return UINT32_C(1);
    if (write || state->file_root < 0) return UINT32_C(6);
    *root = state->file_root;
    *rest = path;
    return UINT32_C(0);
}

"#;

/// `file_write_new` and `file_write_atomic` below the directory of
/// `--allow-write`.
const WRITE_C: &str = r#"#if !defined(_WIN32)
static uint32_t spx_source_write_errno_v1(int error) {
    if (error == ENOENT) return UINT32_C(2);
    if (error == EEXIST) return UINT32_C(3);
    if (error == EACCES || error == EPERM) return UINT32_C(6);
    if (error == ELOOP || error == ENOTDIR) return UINT32_C(7);
    return UINT32_C(5);
}

static bool spx_source_write_all_v1(int file, const uint8_t *bytes, uint64_t length) {
    uint64_t done = UINT64_C(0);
    while (done < length) {
        ssize_t count = write(file, bytes + (size_t)done, (size_t)(length - done));
        if (count < 0 && errno == EINTR) continue;
        if (count <= 0) return false;
        done += (uint64_t)count;
    }
    return true;
}
#endif

static spx_status_token spx_source_file_write_v1(
    struct spx_context *spx_ctx, spx_slice_u8_v1 path, uint64_t path_length,
    spx_slice_u8_v1 data, uint64_t length, bool replace, uint64_t *out
) {
    if (spx_ctx == NULL || spx_ctx->target_state == NULL || out == NULL)
        spx_runtime_invariant_failure("file write state is unavailable");
    *out = UINT64_C(0);
    struct spx_source_command_state_v1 *state =
        (struct spx_source_command_state_v1 *)spx_ctx->target_state;
    /* An attempt and its bytes count before validation. */
    if (state->file_operations < UINT64_MAX) state->file_operations += UINT64_C(1);
    if (length > UINT64_MAX - state->file_reserved)
        return spx_source_file_status_v1(spx_ctx, UINT32_C(4));
    state->file_reserved += length;
    if (state->file_operations > SPX_SOURCE_FILE_OPERATIONS_MAX_V1 ||
        state->file_reserved > SPX_SOURCE_FILE_TOTAL_MAX_V1)
        return spx_source_file_status_v1(spx_ctx, UINT32_C(4));
    if (path_length > path.len) return spx_source_file_status_v1(spx_ctx, UINT32_C(1));
    spx_str_v1 name = { .data = path.ptr, .len = path_length };
    if (!spx_source_path_admitted_v1(state, name))
        return spx_source_file_status_v1(spx_ctx, UINT32_C(1));
    if (length > SPX_SOURCE_FILE_WRITE_MAX_V1 || length > data.len)
        return spx_source_file_status_v1(spx_ctx, UINT32_C(4));
#if defined(_WIN32)
    (void)replace;
    return spx_source_file_status_v1(spx_ctx, UINT32_C(6));
#else
    /* Only a read asks this helper; name it so it is never unused. */
    (void)&spx_source_errno_status_v1;
    int root = -1;
    uint32_t code = spx_source_route_v1(state, name, true, &root, &name);
    if (code != UINT32_C(0)) return spx_source_file_status_v1(spx_ctx, code);
    char component[SPX_SOURCE_FILE_PATH_MAX_V1 + 1u];
    int parent = fcntl(root, F_DUPFD_CLOEXEC, 0);
    if (parent < 0) return spx_source_file_status_v1(spx_ctx, spx_source_write_errno_v1(errno));
    uint64_t start = UINT64_C(0);
    for (uint64_t index = UINT64_C(0); index <= name.len; ++index) {
        if (index != name.len && name.data[index] != (uint8_t)'/') continue;
        uint64_t width = index - start;
        memcpy(component, name.data + start, (size_t)width);
        component[width] = '\0';
        if (index == name.len) break;
        int next = openat(parent, component,
            O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK);
        if (next < 0) {
            code = spx_source_write_errno_v1(errno);
            (void)close(parent);
            return spx_source_file_status_v1(spx_ctx, code);
        }
        (void)close(parent);
        parent = next;
        start = index + UINT64_C(1);
    }
    int file = -1;
    char temporary[64];
    bool keeps = false;
    mode_t kept = (mode_t)0600;
    if (!replace) {
        /* Create-new: no name that exists is opened, and no link followed. */
        file = openat(parent, component,
            O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0600);
        if (file < 0) code = spx_source_write_errno_v1(errno);
    } else {
        struct stat metadata;
        if (fstatat(parent, component, &metadata, AT_SYMLINK_NOFOLLOW) == 0) {
            if (!S_ISREG(metadata.st_mode)) code = UINT32_C(7);
            /* The permission bits of the file that is replaced, no set-id bit. */
            else { keeps = true; kept = metadata.st_mode & (mode_t)0777; }
        } else if (errno != ENOENT) {
            code = spx_source_write_errno_v1(errno);
        }
        static uint64_t spx_source_next_temporary_v1 = UINT64_C(0);
        for (int attempt = 0; code == UINT32_C(0) && file < 0 && attempt < 64; ++attempt) {
            (void)snprintf(temporary, sizeof temporary, ".semaprax-atomic-%ld-%llu",
                (long)getpid(), (unsigned long long)spx_source_next_temporary_v1++);
            if (strcmp(temporary, component) == 0) continue;
            file = openat(parent, temporary,
                O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0600);
            if (file < 0 && errno != EEXIST) code = spx_source_write_errno_v1(errno);
        }
        if (code == UINT32_C(0) && file < 0) code = UINT32_C(5);
    }
    if (code != UINT32_C(0)) {
        (void)close(parent);
        return spx_source_file_status_v1(spx_ctx, code);
    }
    bool moded = !keeps || fchmod(file, kept) == 0;
    bool written = spx_source_write_all_v1(file, data.ptr, length);
    (void)close(file);
    if (!moded || !written) code = UINT32_C(5);
    /* A failed create-new write may leave a partial new file, as on the
       interpreter; a replacement never shows a partial one. */
    if (replace && code == UINT32_C(0) &&
        renameat(parent, temporary, parent, component) != 0)
        code = spx_source_write_errno_v1(errno);
    if (replace && code != UINT32_C(0)) (void)unlinkat(parent, temporary, 0);
    (void)close(parent);
    if (code != UINT32_C(0)) return spx_source_file_status_v1(spx_ctx, code);
    *out = length;
    return SPX_STATUS_SUCCESS;
#endif
}

static __attribute__((unused)) spx_status_token spx_host_file_write_new_v1(
    struct spx_context *spx_ctx, spx_slice_u8_v1 path, uint64_t path_length,
    spx_slice_u8_v1 data, uint64_t length, uint64_t *out
) {
    return spx_source_file_write_v1(spx_ctx, path, path_length, data, length, false, out);
}

static __attribute__((unused)) spx_status_token spx_host_file_write_atomic_v2(
    struct spx_context *spx_ctx, spx_slice_u8_v1 path, uint64_t path_length,
    spx_slice_u8_v1 data, uint64_t length, uint64_t *out
) {
    return spx_source_file_write_v1(spx_ctx, path, path_length, data, length, true, out);
}

"#;

/// What the read of `native_source_command` checks and where it starts, and
/// the same for a run with flags. Each first text stands once in the runtime.
const READ_SWAPS: [(&str, &str); 3] = [
    (
        "    if (!spx_source_path_valid_v1(path)) return spx_source_file_status_v1(spx_ctx, UINT32_C(1));\n",
        "    if (state->file_reserved > SPX_SOURCE_FILE_TOTAL_MAX_V1)\n        return spx_source_file_status_v1(spx_ctx, UINT32_C(4));\n    if (!spx_source_path_admitted_v1(state, path))\n        return spx_source_file_status_v1(spx_ctx, UINT32_C(1));\n",
    ),
    (
        "    if (state->file_root < 0) return spx_source_file_status_v1(spx_ctx, UINT32_C(6));\n",
        "    int spx_root = -1;\n    uint32_t spx_routed = spx_source_route_v1(state, path, false, &spx_root, &path);\n    if (spx_routed != UINT32_C(0)) return spx_source_file_status_v1(spx_ctx, spx_routed);\n",
    ),
    (
        "    int parent = dup(state->file_root);\n",
        "    int parent = fcntl(spx_root, F_DUPFD_CLOEXEC, 0);\n",
    ),
];

const STATUS_SWAPS: [(&str, &str); 3] = [
    (
        "    if (!spx_source_path_valid_v1(path)) return INT64_C(1);\n",
        "    if (!spx_source_path_admitted_v1(state, path)) return INT64_C(1);\n",
    ),
    (
        "    if (state->file_root < 0) return INT64_C(6);\n",
        "    int spx_root = -1;\n    uint32_t spx_routed = spx_source_route_v1(state, path, false, &spx_root, &path);\n    if (spx_routed != UINT32_C(0)) return (int64_t)spx_routed;\n",
    ),
    (
        "    int parent = dup(state->file_root);\n",
        "    int parent = fcntl(spx_root, F_DUPFD_CLOEXEC, 0);\n",
    ),
];

fn swapped(runtime: &str, swaps: &[(&str, &str)]) -> String {
    let mut text = runtime.to_owned();
    for (from, to) in swaps {
        debug_assert_eq!(text.matches(from).count(), 1, "{from}");
        text = text.replacen(from, to, 1);
    }
    text
}

/// The argument, output, file and environment runtime of a run with flags.
pub(super) fn emit_runtime(output: &mut impl COutput, program: &ResolvedProgram) {
    use crate::string_ops::{program_uses_op, StringOp};
    super::native_host_output::emit_reporting_source_command_runtime(output);
    if plain::appends_output(program) {
        super::native_host_output::emit_command_append_runtime(output);
    }
    super::native_command_io::emit_line_runtime(output);
    output.push_str(OUTPUT_TABLE_C);
    let environment = reads_environment(program);
    if environment {
        super::native_emit::environment_io::emit_operations(output);
    }
    let (prefix, first) = if environment {
        (STATE_ENVIRONMENT_C, "environment")
    } else {
        (STATE_COMMAND_C, "command")
    };
    output.push_str(
        &STATE_C
            .replace("@PREFIX@", prefix)
            .replace("@FIRST@", first),
    );
    output.push_str("\n");
    let reads = program_uses_op(program, StringOp::FileReadText);
    let asks = program_uses_op(program, StringOp::FileStatus);
    let writes = writes_files(program);
    if reads || asks || writes {
        output.push_str(plain::FILE_SHARED_RUNTIME_C);
        output.push_str(ROUTE_C);
    }
    if reads {
        output.push_str(&swapped(plain::FILE_TEXT_RUNTIME_C, &READ_SWAPS));
    }
    if asks {
        output.push_str(&swapped(plain::FILE_STATUS_RUNTIME_C, &STATUS_SWAPS));
    }
    if writes {
        output.push_str(WRITE_C);
    }
}

const ADAPTER_C: &str = r#"#if defined(_WIN32)
#include <fcntl.h>
#include <io.h>
#else
#include <fcntl.h>
#include <limits.h>
#include <signal.h>
#include <unistd.h>
#ifndef PATH_MAX
#define PATH_MAX 4096
#endif

/* No flag grants `/`, `/dev` or `/proc`, or a directory in the two: they hold
   standard input and the environment of the process under other names. */
static bool spx_source_grant_withheld_v1(const char *resolved) {
    static const char *const held[] = {"/dev", "/proc"};
    if (strcmp(resolved, "/") == 0) return true;
    for (size_t index = 0u; index < sizeof held / sizeof held[0]; ++index) {
        size_t length = strlen(held[index]);
        if (strncmp(resolved, held[index], length) == 0 &&
            (resolved[length] == '\0' || resolved[length] == '/')) return true;
    }
    return false;
}
#endif

static int spx_source_command_usage_v1(const char *message) {
    (void)fputs(message, stderr);
    (void)fflush(stderr);
    return 2;
}

static bool spx_source_command_flush_v1(FILE *stream, const uint8_t *bytes, uint64_t length) {
    if (length != UINT64_C(0) &&
        fwrite(bytes, sizeof(uint8_t), (size_t)length, stream) != (size_t)length) return false;
    return fflush(stream) == 0;
}

/* Why the run does not start: the parts of one sentence, then status 2. */
static __attribute__((unused)) int spx_source_grant_refusal_v1(
    const char *first, const char *second, const char *third, const char *fourth, const char *fifth
) {
    (void)fprintf(stderr, "@REFUSAL@%s%s%s%s%s\n", first, second, third, fourth, fifth);
    (void)fflush(stderr);
    return 2;
}

#ifndef SPX_NO_ENTRY_WRAPPER
@COMMAND@int main(int argc, char **argv) {
    static struct spx_source_command_state_v1 state;
    struct spx_language_command_input_v1 input = {0};
#if defined(_WIN32)
    (void)argc;
    (void)argv;
    (void)input;
    return spx_source_command_usage_v1("@REFUSAL@`--allow-read`, `--allow-write` and `--allow-env` need a Unix system\n");
#else
    (void)signal(SIGPIPE, SIG_IGN);
    if (argc < 1 || argv == NULL)
        return spx_source_command_usage_v1("SEMAPRAX single-file command accepts at most 16 arguments\n");
    state.file_root = -1;
    static const char *reads[SPX_SOURCE_GRANT_LIMIT_V1];
    static const char *writes[SPX_SOURCE_GRANT_LIMIT_V1];
    static const char *names[SPX_SOURCE_NAME_LIMIT_V1];
    uint32_t read_count = UINT32_C(0);
    uint32_t write_count = UINT32_C(0);
    uint32_t name_count = UINT32_C(0);
    bool many = false;
    int first = 1;
    while (first < argc && argv[first] != NULL) {
        const char *flag = argv[first];
        bool read = strcmp(flag, "--allow-read") == 0;
        bool write = strcmp(flag, "--allow-write") == 0;
        if (!read && !write && strcmp(flag, "--allow-env") != 0) break;
        if (first + 1 >= argc || argv[first + 1] == NULL)
            return spx_source_grant_refusal_v1("`", flag, "` needs a value", "", "");
        const char *value = argv[first + 1];
        if (read) {
            if (read_count < SPX_SOURCE_GRANT_LIMIT_V1) reads[read_count++] = value;
            else many = true;
        } else if (write) {
            if (write_count < SPX_SOURCE_GRANT_LIMIT_V1) writes[write_count++] = value;
            else many = true;
        } else {
            if (name_count < SPX_SOURCE_NAME_LIMIT_V1) names[name_count++] = value;
            else many = true;
        }
        first += 2;
    }
    /* After a flag only `--` begins the arguments: an argument that a caller
       passes on is never read as a flag or as its value. */
    if (first > 1 && first < argc) {
        if (argv[first] == NULL || strcmp(argv[first], "--") != 0)
            return spx_source_grant_refusal_v1("@NO_SEPARATOR@", "", "", "", "");
        ++first;
    }
    /* What the flags say, in the order of `source_grants::refusal`. */
    if (read_count != UINT32_C(0) && !@READS@)
        return spx_source_grant_refusal_v1("`--allow-read`", "@NO_PERMIT_0@", "fs.read", "@NO_PERMIT_1@", "");
    if (write_count != UINT32_C(0) && !@WRITES@)
        return spx_source_grant_refusal_v1("`--allow-write`", "@NO_PERMIT_0@", "fs.write", "@NO_PERMIT_1@", "");
    if (name_count != UINT32_C(0) && !@NAMES@)
        return spx_source_grant_refusal_v1("`--allow-env`", "@NO_PERMIT_0@", "process.environment.read", "@NO_PERMIT_1@", "");
    if (many || read_count + write_count > SPX_SOURCE_GRANT_LIMIT_V1)
        return spx_source_grant_refusal_v1("@TOO_MANY@", "", "", "", "");
    for (uint32_t index = UINT32_C(0); index < name_count; ++index) {
        size_t length = strlen(names[index]);
        if (length == 0u || memchr(names[index], '=', length) != NULL ||
            !spx_command_utf8_v1((const uint8_t *)names[index], (uint64_t)length))
            return spx_source_grant_refusal_v1("`--allow-env ", names[index], "` does not name one variable", "", "");
    }
    if (@WRITES@ && write_count == UINT32_C(0))
        return spx_source_grant_refusal_v1("@MISSING_WRITE@", "", "", "", "");
    if (@NAMES@ && name_count == UINT32_C(0))
        return spx_source_grant_refusal_v1("@MISSING_ENV@", "", "", "", "");
    /* The directories to read, then those to write in. */
    for (uint32_t kind = UINT32_C(0); kind < UINT32_C(2); ++kind) {
        uint32_t count = kind == UINT32_C(0) ? read_count : write_count;
        const char *flag = kind == UINT32_C(0) ? "--allow-read" : "--allow-write";
        for (uint32_t index = UINT32_C(0); index < count; ++index) {
            const char *value = kind == UINT32_C(0) ? reads[index] : writes[index];
            size_t length = strlen(value);
            /* An empty value names nothing; only slashes name the root. */
            size_t kept = length;
            while (kept > 0u && value[kept - 1u] == '/') --kept;
            static char opened[SPX_SOURCE_GRANT_LIMIT_V1][SPX_SOURCE_GRANT_TEXT_MAX_V1 + 1u];
            static char resolved[PATH_MAX];
            uint32_t slot = state.grant_count;
            int root = -1;
            bool withheld = false;
            if (length != 0u && kept <= (size_t)SPX_SOURCE_GRANT_TEXT_MAX_V1) {
                char *text = opened[slot];
                memcpy(text, value, kept);
                text[kept] = '\0';
                const char *named = kept == 0u ? "/" : text;
                /* Resolved once, as a shell resolves it; the descriptor is the scope. */
                if (realpath(named, resolved) != NULL) {
                    withheld = spx_source_grant_withheld_v1(resolved);
                    if (!withheld) root = open(named, O_RDONLY | O_DIRECTORY | O_CLOEXEC | O_NONBLOCK);
                }
            }
            if (withheld)
                return spx_source_grant_refusal_v1("`", flag, " ", value, "@WITHHELD@");
            if (root < 0)
                return spx_source_grant_refusal_v1("cannot open the directory of `", flag, " ", value, "`");
            state.grants[slot] = (struct spx_source_grant_v1){
                .text = opened[slot], .length = (uint64_t)kept, .root = root, .write = kind != UINT32_C(0)
            };
            state.grant_count = slot + UINT32_C(1);
        }
    }
@ENVIRONMENT@    if (argc - first > (int)SPX_COMMAND_ARGUMENT_LIMIT_V1)
        return spx_source_command_usage_v1("SEMAPRAX single-file command accepts at most 16 arguments\n");
    uint64_t total = UINT64_C(0);
    for (int index = first; index < argc; ++index) {
        const char *argument = argv[index];
        uint64_t length = UINT64_C(0);
        while (argument != NULL && length <= SPX_COMMAND_INPUT_CAPACITY_V1 && argument[length] != '\0') ++length;
        if (argument == NULL || length > SPX_COMMAND_INPUT_CAPACITY_V1 - total ||
            !spx_command_utf8_v1(length == UINT64_C(0) ? NULL : (const uint8_t *)argument, length))
            return spx_source_command_usage_v1("SEMAPRAX single-file command arguments must be UTF-8 and at most 65536 bytes\n");
        input.arguments[input.argument_count++] = (spx_str_v1){
            .data = length == UINT64_C(0) ? NULL : (const uint8_t *)argument, .len = length
        };
        total += length;
    }
@STDIN@    if (!spx_language_command_input_is_valid_v1(&input))
        return spx_source_command_usage_v1("SEMAPRAX single-file command arguments are invalid\n");
    state.command.input = &input;
    state.file_root = open(".", O_RDONLY | O_DIRECTORY | O_CLOEXEC);
    struct spx_status_entry spx_status_entries[UINT32_C(1)];
    struct spx_context spx_ctx = {0};
    if (!spx_context_init(&spx_ctx, UINT64_C(1), spx_status_entries, UINT32_C(1), NULL, NULL, &state)) {
        fputs("SEMAPRAX native runtime invariant failure: context initialization\n", stderr);
        return 72;
    }
    int64_t result = INT64_C(0);
    spx_status_token status = @ROOT@(&spx_ctx, &result);
    if (state.file_root >= 0) (void)close(state.file_root);
    for (uint32_t index = UINT32_C(0); index < state.grant_count; ++index)
        (void)close(state.grants[index].root);
    if (status != SPX_STATUS_SUCCESS) {
        (void)spx_public_failure(&spx_ctx, status);
        spx_source_command_unpublished_v1(&state.command.output);
        return 1;
    }
    if (result < INT64_C(0) || result > INT64_C(255)) {
        fprintf(stderr, "SEMAPRAX single-file command: main returned %lld, outside the exit status range 0..=255@MAIN_AT@\n  help: @EXIT_HELP@\n", (long long)result);
        spx_source_command_unpublished_v1(&state.command.output);
        return 1;
    }
    if (!spx_source_command_flush_v1(stderr, state.command.output.stderr_bytes, state.command.output.stderr_length) ||
        !spx_source_command_flush_v1(stdout, state.command.output.stdout_bytes, state.command.output.stdout_length))
        return 1;
    return (int)result;
#endif
}
#undef command
#endif
"#;

/// With the environment the state begins with the environment command state,
/// as the helpers of the snapshot read it, and the command state is its first
/// member. `main` and what is written into it later name `state.command`.
const COMMAND_IN_ENVIRONMENT_C: &str = "#define command environment.command\n";

/// The snapshot of the named variables that are set, in the order of the
/// bytes of their names. A name given twice counts once.
const ENVIRONMENT_C: &str = r#"    static struct spx_environment_snapshot_v1 granted;
    /* The snapshot is built here, in order and within its bound. */
    (void)&spx_environment_input_is_valid_v1;
    uint64_t environment_bytes = UINT64_C(0);
    for (uint32_t index = UINT32_C(0); index < name_count; ++index) {
        const char *name = names[index];
        bool repeated = false;
        for (uint32_t earlier = UINT32_C(0); earlier < index; ++earlier)
            repeated = repeated || strcmp(names[earlier], name) == 0;
        const char *value = repeated ? NULL : getenv(name);
        if (value == NULL) continue;
        uint64_t name_length = (uint64_t)strlen(name);
        uint64_t value_length = (uint64_t)strlen(value);
        if (value_length > SPX_COMMAND_INPUT_CAPACITY_V1 ||
            !spx_command_utf8_v1(value_length == UINT64_C(0) ? NULL : (const uint8_t *)value, value_length))
            return spx_source_grant_refusal_v1("the value of `", name, "` is not UTF-8 text", "", "");
        environment_bytes += name_length + value_length;
        if (environment_bytes > UINT64_C(@ENVIRONMENT_BYTES@))
            return spx_source_grant_refusal_v1("@TOO_LONG@", "", "", "", "");
        struct spx_environment_entry_v1 entry = {
            .name = { .data = (const uint8_t *)name, .len = name_length },
            .value = {
                .data = value_length == UINT64_C(0) ? NULL : (const uint8_t *)value,
                .len = value_length
            }
        };
        uint32_t at = granted.count++;
        while (at > UINT32_C(0) &&
            spx_environment_key_before_v1(entry.name, granted.entries[at - UINT32_C(1)].name)) {
            granted.entries[at] = granted.entries[at - UINT32_C(1)];
            --at;
        }
        granted.entries[at] = entry;
    }
    state.environment.environment = &granted;
"#;

/// Emit the process `main` of a run with flags: take the flags, snapshot argv
/// and the named variables, run the root, settle, then publish.
pub(super) fn emit_process_adapter(
    output: &mut impl COutput,
    root_symbol: &str,
    program: &ResolvedProgram,
) {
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
    let stdin = if crate::source_command::reads_stdin(&program.permits) {
        plain::STDIN_SNAPSHOT_C.replace("{refusal}", crate::source_command::STDIN_REFUSAL)
    } else {
        String::new()
    };
    let constant = |permitted: bool| if permitted { "true" } else { "false" };
    let names = reads_environment(program);
    let environment = if names {
        ENVIRONMENT_C
            .replace(
                "@ENVIRONMENT_BYTES@",
                &grants::MAX_ENVIRONMENT_BYTES.to_string(),
            )
            .replace("@TOO_LONG@", grants::TOO_LONG)
    } else {
        String::new()
    };
    // The texts of the program come last, so none of them is read as a mark.
    let adapter = ADAPTER_C
        .replace("@ENVIRONMENT@", &environment)
        .replace("@STDIN@", &stdin)
        .replace("@REFUSAL@", grants::REFUSAL)
        .replace("@NO_PERMIT_0@", grants::NO_PERMIT[0])
        .replace("@NO_PERMIT_1@", grants::NO_PERMIT[1])
        .replace("@TOO_MANY@", grants::TOO_MANY)
        .replace("@MISSING_WRITE@", grants::MISSING_WRITE)
        .replace("@MISSING_ENV@", grants::MISSING_ENV)
        .replace("@NO_SEPARATOR@", grants::NO_SEPARATOR)
        .replace("@WITHHELD@", grants::WITHHELD)
        .replace(
            "@COMMAND@",
            if names { COMMAND_IN_ENVIRONMENT_C } else { "" },
        )
        .replace(
            "@READS@",
            constant(permits(program, crate::filesystem_ops::READ_EFFECT)),
        )
        .replace(
            "@WRITES@",
            constant(permits(program, crate::filesystem_ops::WRITE_EFFECT)),
        )
        .replace("@NAMES@", constant(names))
        .replace("@EXIT_HELP@", crate::source_command::EXIT_STATUS_HELP)
        .replace("@MAIN_AT@", &main_at)
        .replace("@ROOT@", root_symbol);
    output.push_str(&adapter);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_read_runtime_holds_every_text_that_is_swapped() {
        for (runtime, swaps) in [
            (plain::FILE_TEXT_RUNTIME_C, &READ_SWAPS),
            (plain::FILE_STATUS_RUNTIME_C, &STATUS_SWAPS),
        ] {
            for (from, to) in swaps {
                assert_eq!(runtime.matches(from).count(), 1, "{from}");
                assert!(swapped(runtime, swaps).contains(to), "{to}");
            }
        }
    }

    #[test]
    fn the_adapter_has_one_place_for_the_clock_and_no_open_mark() {
        assert_eq!(
            ADAPTER_C
                .matches("    state.command.input = &input;\n")
                .count(),
            1
        );
        for sentence in [
            grants::MISSING_WRITE,
            grants::MISSING_ENV,
            grants::TOO_MANY,
            grants::TOO_LONG,
        ] {
            assert!(!sentence.contains(['"', '\\', '%', '@']), "{sentence}");
        }
    }
}
