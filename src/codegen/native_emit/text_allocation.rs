//! A `string` constructor without memory ends the call with a status.
//!
//! `spx_string_from_literal` and the constructors over it return `NULL`. The
//! emitted call site then leaves the function through one shared exit, which
//! releases every live owner. The plan names no such exit, because the failure
//! belongs to the host and not to the operation.

use super::output_profile::StringRuntimeSelection;
use super::*;
use std::borrow::Cow;

const ABORT: &str = "spx_runtime_invariant_failure(\"string allocation failed\");";
const CONSTRUCT: &str = "spx_string_from_literal(";

const RUNTIME_C: &str = r#"/* The host has no memory for a string. */
static __attribute__((unused)) spx_status_token spx_string_memory_failure_v1(
    struct spx_context *spx_ctx
) {
    spx_status_token token = SPX_STATUS_SUCCESS;
    if (!spx_status_record_adapter(spx_ctx, "semaprax.allocation.v1", UINT32_C(1),
        SPX_STATUS_CLASS_ADAPTER, SPX_RETRYABILITY_FALSE, &token)) {
        spx_runtime_invariant_failure("string allocation status could not be recorded");
    }
    return token;
}
"#;

/// For runtimes that still have no way to report the failure.
const REQUIRED_C: &str = r#"static __attribute__((unused)) char *spx_string_required_v1(
    const char *spx_data, uint64_t spx_len
) {
    char *spx_copy = spx_string_from_literal(spx_data, spx_len);
    if (spx_copy == NULL) spx_runtime_invariant_failure("string allocation failed");
    return spx_copy;
}
"#;

/// The part of the runtime that the constructors do not contain.
pub(super) fn emit_runtime(output: &mut impl COutput, strings: StringRuntimeSelection) {
    if strings.allocation_status {
        output.push_str(RUNTIME_C);
        output.push_str(REQUIRED_C);
    }
}

/// `runtime` with constructors that return `NULL`, for the profiles that check.
pub(super) fn constructors(strings: StringRuntimeSelection, runtime: &str) -> Cow<'_, str> {
    if strings.allocation_status {
        Cow::Owned(runtime.replace(ABORT, "return NULL;"))
    } else {
        Cow::Borrowed(runtime)
    }
}

/// `runtime` of the maps, whose copies still end the process.
pub(super) fn required(strings: StringRuntimeSelection, runtime: &str) -> Cow<'_, str> {
    if strings.allocation_status {
        Cow::Owned(runtime.replace(CONSTRUCT, "spx_string_required_v1("))
    } else {
        Cow::Borrowed(runtime)
    }
}

const EXIT: &str = "spx_text_memory";

impl<O: COutput> CEmitter<'_, O> {
    /// Leave when `value`, a constructor result that owns nothing yet, is `NULL`.
    pub(super) fn emit_text_allocation_check(&mut self, value: &str) {
        if let Some(exit) = self.text_memory_exit() {
            self.line(&format!("if ({value} == NULL) goto {exit};"));
        }
    }

    /// The label of the function's exit, in a profile that has one.
    pub(super) fn text_memory_exit(&mut self) -> Option<&'static str> {
        let reports = self.output_profile.string_runtime().allocation_status;
        self.text_memory_used |= reports;
        reports.then_some(EXIT)
    }

    /// Emit the exit after the last statement, if the body uses it.
    pub(super) fn emit_text_memory_exit(&mut self) {
        if !self.text_memory_used {
            return;
        }
        let exact = self.exact_terminal_routes();
        self.line("goto spx_epilogue;");
        self.label(EXIT);
        self.line("spx_status = spx_string_memory_failure_v1(spx_ctx);");
        let owners = (self.bytes_plan).map_or_else(String::new, |plan| plan.every_owner(!exact));
        for line in owners.lines() {
            self.line(line.trim_start());
        }
        if exact {
            self.line("spx_canonical_cleanup_done = true;");
        }
        self.line("goto spx_epilogue;");
    }
}
