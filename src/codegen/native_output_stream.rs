//! Output of a single-file program that is published while the program runs
//! (`docs/PRINTLN-V1.md`, "When output appears").
//!
//! The runtime and the adapter of [`super::native_source_command`] are those of
//! the Project source command, which stages both channels until its root settles
//! and keeps its exact bytes. This module gives the emitted text of a single
//! file the other sink. It replaces whole statements of the runtime and the
//! adapter. Each spans several lines, so no text of the program can match one.

use crate::diagnostic::Diagnostic;

/// Make the emitted single-file program publish each completed write at once.
pub(super) fn publish_as_written(mut source: String) -> Result<String, Diagnostic> {
    let unpublished = super::native_host_output::unpublished_report();
    let staging = super::native_host_output::STAGING_C;
    for (staged, streamed) in [
        (staging, STREAM_C),
        (unpublished.as_str(), PUBLISHED_C),
        (WRITE_COPY, STREAM_WRITE),
    ] {
        replace(&mut source, staged, streamed)?;
    }
    if source.contains(APPEND_COPY) {
        replace(&mut source, APPEND_COPY, STREAM_WRITE)?;
    }
    replace(&mut source, OVER_BUDGET, STREAM_OVER_BUDGET)?;
    // The program follows the runtime and precedes the adapter.
    replace(&mut source, FAILURE, STREAM_FAILURE)?;
    if source.contains(PRINTING_END) {
        replace(&mut source, PRINTING_MODE, "")?;
        replace(&mut source, PRINTING_START, STREAM_PRINTING_START)?;
        replace(&mut source, PRINTING_END, STREAM_PRINTING_END)?;
    } else {
        replace(&mut source, COMMAND_FLUSH, "")?;
        replace(&mut source, COMMAND_RANGE, STREAM_COMMAND_RANGE)?;
        replace(&mut source, COMMAND_END, STREAM_COMMAND_END)?;
    }
    Ok(source)
}

fn replace(source: &mut String, staged: &str, streamed: &str) -> Result<(), Diagnostic> {
    let at = source.find(staged).ok_or_else(|| {
        super::backend_error("single-file command runtime has no staged output to replace")
    })?;
    source.replace_range(at..at + staged.len(), streamed);
    Ok(())
}

/// The sink. A terminal gets each write, a pipe each write that ends or crosses
/// a line, and a regular file full blocks. A run that is interrupted or aborts
/// while a file is owed bytes writes them first. Stderr is never held back, and
/// what stdout holds goes first, so both channels keep the program's order.
const STREAM_C: &str = r#"#include <errno.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#if !defined(_WIN32)
#include <sys/stat.h>
#include <unistd.h>
#endif
#define SPX_OUTPUT_BLOCK_V1 65536u

struct spx_command_output_staging_v1 {
    uint64_t stdout_length;
    uint64_t stderr_length;
    uint64_t line_breaks;
    bool stdout_open;
    bool stderr_open;
};

enum { SPX_OUTPUT_UNKNOWN_V1, SPX_OUTPUT_WRITES_V1, SPX_OUTPUT_LINES_V1, SPX_OUTPUT_BLOCKS_V1 };
static int spx_output_mode_v1 = SPX_OUTPUT_UNKNOWN_V1;
static volatile size_t spx_output_held_v1 = 0u;
static volatile sig_atomic_t spx_output_sending_v1 = 0;
static uint8_t spx_output_block_v1[SPX_OUTPUT_BLOCK_V1];

static bool spx_output_send_v1(bool stderr_channel, const uint8_t *bytes, size_t length) {
#if defined(_WIN32)
    FILE *stream = stderr_channel ? stderr : stdout;
    return fwrite(bytes, 1u, length, stream) == length && fflush(stream) == 0;
#else
    while (length != 0u) {
        ssize_t count = write(stderr_channel ? STDERR_FILENO : STDOUT_FILENO, bytes, length);
        if (count < 0) {
            if (errno == EINTR) continue;
            return false;
        }
        bytes += (size_t)count;
        length -= (size_t)count;
    }
    return true;
#endif
}

static bool spx_output_flush_v1(void) {
    size_t length = spx_output_held_v1;
    if (length == 0u) return true;
    spx_output_sending_v1 = 1;
    __atomic_signal_fence(__ATOMIC_SEQ_CST);
    bool sent = spx_output_send_v1(false, spx_output_block_v1, length);
    spx_output_held_v1 = 0u;
    __atomic_signal_fence(__ATOMIC_SEQ_CST);
    spx_output_sending_v1 = 0;
    return sent;
}

#if !defined(_WIN32)
static void spx_output_interrupted_v1(int number) {
    if (spx_output_sending_v1 == 0)
        (void)spx_output_send_v1(false, spx_output_block_v1, spx_output_held_v1);
    (void)signal(number, SIG_DFL);
    (void)raise(number);
}
#endif

static void spx_output_open_v1(void) {
    spx_output_mode_v1 = SPX_OUTPUT_LINES_V1;
#if !defined(_WIN32)
    struct stat target;
    if (isatty(STDOUT_FILENO)) {
        spx_output_mode_v1 = SPX_OUTPUT_WRITES_V1;
    } else if (fstat(STDOUT_FILENO, &target) == 0 && S_ISREG(target.st_mode)) {
        static const int ends[] = {SIGINT, SIGTERM, SIGHUP, SIGABRT};
        spx_output_mode_v1 = SPX_OUTPUT_BLOCKS_V1;
        for (size_t at = 0u; at < sizeof ends / sizeof ends[0]; ++at) {
            if (signal(ends[at], spx_output_interrupted_v1) == SIG_IGN)
                (void)signal(ends[at], SIG_IGN);
        }
    }
#endif
}

static bool spx_output_stdout_v1(const uint8_t *bytes, size_t length, bool line) {
    if (spx_output_mode_v1 == SPX_OUTPUT_UNKNOWN_V1) spx_output_open_v1();
    if (length > SPX_OUTPUT_BLOCK_V1 - spx_output_held_v1 && !spx_output_flush_v1()) return false;
    bool now = spx_output_mode_v1 == SPX_OUTPUT_WRITES_V1 ||
        (spx_output_mode_v1 == SPX_OUTPUT_LINES_V1 && line);
    if (length > SPX_OUTPUT_BLOCK_V1 || (now && spx_output_held_v1 == 0u))
        return spx_output_send_v1(false, bytes, length);
    memcpy(spx_output_block_v1 + spx_output_held_v1, bytes, length);
    __atomic_signal_fence(__ATOMIC_SEQ_CST);
    spx_output_held_v1 += length;
    return !now || spx_output_flush_v1();
}

/* A checked write: count it and publish it. A sink that takes no more bytes
   ends the program here. */
static __attribute__((unused)) void spx_output_publish_v1(
    struct spx_command_output_staging_v1 *output,
    spx_slice_u8_v1 value,
    bool stderr_channel
) {
    if (value.len == UINT64_C(0)) return;
    size_t length = (size_t)value.len;
    const uint8_t *end = value.ptr + length;
    const uint8_t *next = value.ptr;
    uint64_t breaks = UINT64_C(0);
    while (next != end && (next = memchr(next, '\n', (size_t)(end - next))) != NULL) {
        ++breaks;
        ++next;
    }
    output->line_breaks += breaks;
    if (stderr_channel) {
        output->stderr_length += value.len;
        output->stderr_open = end[-1] != (uint8_t)'\n';
        if (!spx_output_flush_v1() || !spx_output_send_v1(true, value.ptr, length)) exit(1);
    } else {
        output->stdout_length += value.len;
        output->stdout_open = end[-1] != (uint8_t)'\n';
        if (!spx_output_stdout_v1(value.ptr, length, breaks != UINT64_C(0))) {
            (void)fputs("SEMAPRAX program: cannot write stdout\n", stderr);
            exit(1);
        }
    }
}

"#;

/// The text of `source_command::published_output`.
const PUBLISHED_C: &str = r#"static __attribute__((unused)) void spx_source_command_published_v1(const struct spx_command_output_staging_v1 *output) {
    uint64_t bytes = output->stdout_length + output->stderr_length;
    if (bytes == UINT64_C(0)) return;
    uint64_t lines = output->line_breaks + (output->stdout_open ? UINT64_C(1) : UINT64_C(0)) +
        (output->stderr_open ? UINT64_C(1) : UINT64_C(0));
    fprintf(stderr, "  published before the failure: %llu line%s (%llu byte%s) of output\n",
        (unsigned long long)lines, lines == UINT64_C(1) ? "" : "s",
        (unsigned long long)bytes, bytes == UINT64_C(1) ? "" : "s");
}

"#;

const WRITE_COPY: &str = r#"    uint8_t *destination = stderr_channel ? staging->stderr_bytes : staging->stdout_bytes;
    if (value.len != UINT64_C(0)) {
        memcpy(destination, value.ptr, (size_t)value.len);
    }
    if (stderr_channel) {
        staging->stderr_length = value.len;
    } else {
        staging->stdout_length = value.len;
    }
"#;

const APPEND_COPY: &str = r#"    uint64_t offset = stderr_channel ? staging->stderr_length : staging->stdout_length;
    uint8_t *destination = stderr_channel ? staging->stderr_bytes : staging->stdout_bytes;
    if (value.len != UINT64_C(0)) {
        memcpy(destination + (size_t)offset, value.ptr, (size_t)value.len);
    }
    if (stderr_channel) {
        staging->stderr_length += value.len;
    } else {
        staging->stdout_length += value.len;
    }
"#;

const STREAM_WRITE: &str = "    spx_output_publish_v1(staging, value, stderr_channel);\n";

const OVER_BUDGET: &str = r#"        (void)spx_public_failure(spx_ctx, status);
        spx_source_command_unpublished_v1(
            (const struct spx_command_output_staging_v1 *)spx_ctx->target_state);
"#;

const STREAM_OVER_BUDGET: &str = r#"        (void)spx_output_flush_v1();
        (void)spx_public_failure(spx_ctx, status);
        spx_source_command_published_v1(
            (const struct spx_command_output_staging_v1 *)spx_ctx->target_state);
"#;

const FAILURE: &str = r#"    if (status != SPX_STATUS_SUCCESS) {
        (void)spx_public_failure(&spx_ctx, status);
        spx_source_command_unpublished_v1(&state.command.output);
"#;

const STREAM_FAILURE: &str = r#"    bool written = spx_output_flush_v1();
    if (status != SPX_STATUS_SUCCESS) {
        (void)spx_public_failure(&spx_ctx, status);
        spx_source_command_published_v1(&state.command.output);
"#;

const PRINTING_MODE: &str = r#"#if defined(_WIN32)
    if (_setmode(_fileno(stdout), _O_BINARY) == -1) {
        fputs("SEMAPRAX native runtime invariant failure: stdout binary mode\n", stderr);
        return 72;
    }
#endif
"#;

const PRINTING_START: &str = r#"    state.command.input = &input;
    state.file_root = -1;
"#;

const STREAM_PRINTING_START: &str = r#"    state.command.input = &input;
    state.file_root = -1;
#if defined(_WIN32)
    if (_setmode(_fileno(stdout), _O_BINARY) == -1) {
        fputs("SEMAPRAX native runtime invariant failure: stdout binary mode\n", stderr);
        return 72;
    }
#endif
"#;

const PRINTING_END: &str = r#"    size_t length = (size_t)state.command.output.stdout_length;
    if ((length != 0u && fwrite(state.command.output.stdout_bytes, 1u, length, stdout) != length) ||
        printf("%lld\n", (long long)result) < 0 || fflush(stdout) != 0) {
"#;

const STREAM_PRINTING_END: &str = r#"    if (!written || printf("%lld\n", (long long)result) < 0 || fflush(stdout) != 0) {
"#;

const COMMAND_FLUSH: &str = r#"static bool spx_source_command_flush_v1(FILE *stream, const uint8_t *bytes, uint64_t length) {
    if (length != UINT64_C(0) &&
        fwrite(bytes, sizeof(uint8_t), (size_t)length, stream) != (size_t)length) return false;
    return fflush(stream) == 0;
}

"#;

const COMMAND_RANGE: &str = "        spx_source_command_unpublished_v1(&state.command.output);\n        return 1;\n    }\n    if (!spx_source_command_flush_v1(stderr,";

const STREAM_COMMAND_RANGE: &str = "        spx_source_command_published_v1(&state.command.output);\n        return 1;\n    }\n    if (!spx_source_command_flush_v1(stderr,";

const COMMAND_END: &str = r#"    if (!spx_source_command_flush_v1(stderr, state.command.output.stderr_bytes, state.command.output.stderr_length) ||
        !spx_source_command_flush_v1(stdout, state.command.output.stdout_bytes, state.command.output.stdout_length))
        return 1;
"#;

const STREAM_COMMAND_END: &str = r#"    if (!written) {
        (void)fputs("SEMAPRAX program: cannot write stdout\n", stderr);
        return 1;
    }
"#;
