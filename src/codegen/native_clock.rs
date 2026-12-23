//! Native host time for `clock_read`. The generated `main` samples the clock
//! once, before the program starts, into the invocation state. Only programs
//! that permit `clock.read` contain any of this, so all other generated code
//! keeps its bytes.
//!
//! Defining `SPX_HOST_CLOCK_MS_V1` when compiling the emitted C replaces the
//! system clock with a fixed time.

use crate::diagnostic::Diagnostic;
use crate::hir::ResolvedProgram;

const SAMPLE_C: &str = r#"#include <time.h>
#define SPX_CLOCK_MAX_MS_V1 INT64_C(253402300799999)

static bool spx_clock_sample_v1(int64_t *result_out) {
#if defined(SPX_HOST_CLOCK_MS_V1)
    int64_t value = (int64_t)(SPX_HOST_CLOCK_MS_V1);
#else
    struct timespec now;
    if (timespec_get(&now, TIME_UTC) != TIME_UTC) return false;
    if ((int64_t)now.tv_sec < INT64_C(0) ||
        (int64_t)now.tv_sec > SPX_CLOCK_MAX_MS_V1 / INT64_C(1000)) return false;
    int64_t value = (int64_t)now.tv_sec * INT64_C(1000) + (int64_t)now.tv_nsec / INT64_C(1000000);
#endif
    if (value < INT64_C(0) || value > SPX_CLOCK_MAX_MS_V1) return false;
    *result_out = value;
    return true;
}

"#;
const READ_C: &str = r#"static __attribute__((unused)) spx_status_token spx_host_clock_read_v1(
    struct spx_context *spx_ctx,
    int64_t *result_out
) {
    if (result_out == NULL)
        spx_runtime_invariant_failure("clock_read result slot is unavailable");
    *result_out = spx_command_state_v1(spx_ctx)->clock_ms;
    return SPX_STATUS_SUCCESS;
}

"#;
const STATE: &str = "    bool stdin_consumed;\n";
const READ: &str = "static spx_status_token spx_host_args_len_v1(\n";
const LINE_INPUT: &str = "    state.input = input;\n";
const DECLARED_INPUT: &str = "    state.environment.command.input = &input;\n";
const SOURCE_INPUT: &str = "    state.command.input = &input;\n";

/// Add the clock to one emitted command program that permits it.
pub(super) fn attach(program: &ResolvedProgram, source: String) -> Result<String, Diagnostic> {
    if !crate::clock_ops::permitted(&program.permits) {
        return Ok(source);
    }
    let (input, sample) = if source.contains(SOURCE_INPUT) {
        (
            SOURCE_INPUT,
            "    if (!spx_clock_sample_v1(&state.command.clock_ms))\n        return spx_source_command_usage_v1(\"SEMAPRAX single-file command cannot read the clock\\n\");\n",
        )
    } else {
        (
            LINE_INPUT,
            "    if (!spx_clock_sample_v1(&state.clock_ms)) return 0;\n",
        )
    };
    insert(source, &[SAMPLE_C, READ_C].concat(), input, sample)
}

/// Add the clock to one test program that permits it. The time is a constant,
/// so the program has no call that reads the real one. Without a supplied time
/// no test of the program uses the clock.
pub(super) fn attach_declared(
    program: &ResolvedProgram,
    source: String,
    clock_ms: Option<i64>,
) -> Result<String, Diagnostic> {
    if !crate::clock_ops::permitted(&program.permits) {
        return Ok(source);
    }
    let time = clock_ms.unwrap_or(0);
    let supply = format!("    state.environment.command.clock_ms = INT64_C({time});\n");
    insert(source, READ_C, DECLARED_INPUT, &supply)
}

fn insert(source: String, runtime: &str, input: &str, supply: &str) -> Result<String, Diagnostic> {
    let mut output = source;
    for (anchor, before, after) in [
        (STATE, "", "    int64_t clock_ms;\n"),
        (READ, runtime, ""),
        (input, "", supply),
    ] {
        if output.matches(anchor).count() != 1 {
            return Err(super::backend_error(
                "native clock runtime does not match its command runtime",
            ));
        }
        output = output.replacen(anchor, &[before, anchor, after].concat(), 1);
    }
    Ok(output)
}
