//! A `string` or `Bytes` constructor without memory ends the call with a status.
//!
//! `spx_string_from_literal` and the constructors over it return `NULL`. The
//! emitted call site then leaves the function, mostly through one shared exit, which
//! releases every live owner in the order that the plan implies. The plan names
//! no such exit, because the failure belongs to the host and not to the operation.
//! An operation that can also fail in the language, such as `map_add`, has an exit
//! of its own in the plan and takes that one.

use super::output_profile::StringRuntimeSelection;
use super::*;
use std::borrow::Cow;

const ABORT: &str = "spx_runtime_invariant_failure(\"string allocation failed\");";

const RUNTIME_C: &str = r#"/* The host has no memory for a value. */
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

/// For the map helpers of a profile that cannot report the failure. The string
/// constructors of such a profile end the process themselves.
const FATAL_C: &str = r#"static __attribute__((unused)) spx_status_token spx_string_memory_failure_v1(
    struct spx_context *spx_ctx
) {
    (void)spx_ctx;
    spx_runtime_invariant_failure("map allocation failed");
    return SPX_STATUS_SUCCESS;
}
"#;

/// Whether [`emit_runtime`] defines the function that records the status.
///
/// The helpers of a selected final-UTF-8 program are emitted as ordinary
/// functions, so their constructor sites name that function, though the
/// constructors of that profile end the process before a site can call it.
fn defines_status(program: &ResolvedProgram, strings: StringRuntimeSelection) -> bool {
    let allocates = strings.command_carriers
        || owned_carrier::needs_string_runtime(program, strings)
        || owned_carrier::uses_bytes(program);
    (strings.allocation_status || strings.selected_final_utf8) && allocates
}

/// The part of the runtime that the constructors do not contain.
pub(super) fn emit_runtime(
    output: &mut impl COutput,
    program: &ResolvedProgram,
    strings: StringRuntimeSelection,
) {
    if defines_status(program, strings) {
        output.push_str(RUNTIME_C);
    }
}

/// What the map helpers call without memory, where [`emit_runtime`] gives none.
pub(super) fn emit_map_runtime(
    output: &mut impl COutput,
    program: &ResolvedProgram,
    strings: StringRuntimeSelection,
) {
    if !strings.allocation_status && !defines_status(program, strings) {
        output.push_str(FATAL_C);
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

const EXIT: &str = "spx_text_memory";
const STATUS: &str = "spx_status = spx_string_memory_failure_v1(spx_ctx);";

fn without_storage(value: &str) -> String {
    format!("{value}.ptr == NULL && {value}.len != UINT64_C(0)")
}

impl<O: COutput> CEmitter<'_, O> {
    /// Leave when `value`, a constructor result that owns nothing yet, is `NULL`.
    pub(super) fn emit_text_allocation_check(&mut self, value: &str) -> Result<(), Diagnostic> {
        if let Some(leave) = self.text_memory_leave()? {
            self.line(&format!("if ({value} == NULL) {leave}"));
        }
        Ok(())
    }

    /// Leave when `value`, a fresh `Bytes` that no slot owns yet, has a length
    /// but no storage.
    pub(super) fn emit_byte_allocation_check(&mut self, value: &str) -> Result<(), Diagnostic> {
        if let Some(leave) = self.text_memory_leave()? {
            self.line(&format!("if ({}) {leave}", without_storage(value)));
        }
        Ok(())
    }

    /// The same for an operation with its own failure exit in the plan.
    pub(super) fn emit_planned_byte_allocation_check(
        &mut self,
        value: &str,
    ) -> Result<(), Diagnostic> {
        if self.output_profile.string_runtime().allocation_status {
            self.line(&format!("if ({}) {STATUS}", without_storage(value)));
            self.emit_operation_failure_check()?;
        }
        Ok(())
    }

    /// The statement that leaves without memory, in a profile that reports it.
    pub(super) fn text_memory_leave(&mut self) -> Result<Option<String>, Diagnostic> {
        if !self.output_profile.string_runtime().allocation_status {
            return Ok(None);
        }
        let planned = self
            .unplanned_leave(EXIT)
            .and_then(|leave| Ok((leave, self.refusal_orders()?.shared().is_some())));
        let (leave, shared) = match planned {
            Ok(planned) => planned,
            // The site has no release in the plan. See `aborts_without_release_slots`.
            Err(_) if self.output_profile.aborts_without_release_slots() => {
                return Ok(Some(format!("{{ {ABORT} }}")));
            }
            Err(refusal) => return Err(refusal),
        };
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
