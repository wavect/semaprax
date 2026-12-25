//! A `string` constructor without memory ends the call with a status.
//!
//! `spx_string_from_literal` and the constructors over it return `NULL`. The
//! emitted call site then leaves the function, mostly through one shared exit, which
//! releases every live owner in the order that the plan implies. The plan names
//! no such exit, because the failure belongs to the host and not to the operation.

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
pub(super) const REQUIRED_C: &str = r#"static __attribute__((unused)) char *spx_string_required_v1(
    const char *spx_data, uint64_t spx_len
) {
    char *spx_copy = spx_string_from_literal(spx_data, spx_len);
    if (spx_copy == NULL) spx_runtime_invariant_failure("string allocation failed");
    return spx_copy;
}
"#;

/// The part of the runtime that the constructors do not contain.
pub(super) fn emit_runtime(output: &mut impl COutput, strings: StringRuntimeSelection) {
    // Selected UTF-8 keeps the root's own constructor and release path,
    // but its ordinary helper functions emit legacy allocation exits.
    if strings.allocation_status || strings.selected_final_utf8 {
        output.push_str(RUNTIME_C);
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
const STATUS: &str = "spx_status = spx_string_memory_failure_v1(spx_ctx);";

impl<O: COutput> CEmitter<'_, O> {
    /// Leave when `value`, a constructor result that owns nothing yet, is `NULL`.
    pub(super) fn emit_text_allocation_check(&mut self, value: &str) -> Result<(), Diagnostic> {
        if let Some(leave) = self.text_memory_leave()? {
            self.line(&format!("if ({value} == NULL) {leave}"));
        }
        Ok(())
    }

    /// The statement that leaves without memory, in a profile that reports it.
    pub(super) fn text_memory_leave(&mut self) -> Result<Option<String>, Diagnostic> {
        if !self.output_profile.string_runtime().allocation_status {
            return Ok(None);
        }
        let leave = self.unplanned_leave(EXIT)?;
        let shared = self.shares_unplanned_exit();
        self.text_memory_used |= shared;
        Ok(Some(if shared {
            leave
        } else {
            format!("{{ {STATUS} {leave} }}")
        }))
    }

    /// Record the status where those jumps arrive. The unplanned exit follows.
    pub(super) fn emit_text_memory_status(&mut self) {
        if self.text_memory_used {
            self.label(EXIT);
            self.line(STATUS);
        }
    }
}
