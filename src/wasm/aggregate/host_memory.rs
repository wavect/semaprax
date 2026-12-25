//! What a module does when the host has no memory for a value.
//!
//! The imports of `browser_runtime.js` that make a text, `Bytes` or a map then
//! give zero, which no carrier is, or the status 38, and have changed nothing.
//! The module releases every live owner in the order of the cleanup plan and
//! fails with the status of the native backend, `semaprax.allocation.v1` code 1.
//!
//! An older module would read that zero as a value. So a module with these checks
//! has the custom section [`SECTION`], and the loader refuses one without it.
use super::*;

/// The private wire status, as `spx_contract_fail` of the loader reads it.
pub(super) const STATUS: i32 = 38;
/// The same name is `SPX_HOST_MEMORY` in `browser_runtime.js`.
const SECTION: &str = "semaprax.host-memory.v1";

fn mark_id() -> FunctionExecutionId {
    FunctionExecutionId::Monomorphic(DeclarationId::new("core.wasm.host-memory.v1"))
}

/// Lets the functions of this module check. The index is that of no function they
/// call; the entry only says that the host gives these results.
pub(super) fn select(indexes: &mut HashMap<FunctionExecutionId, u32>, checks: bool) {
    if checks {
        indexes.insert(mark_id(), 0);
    }
}

/// Marks a module that checks.
pub(super) fn append_section(module: &mut Vec<u8>, indexes: &HashMap<FunctionExecutionId, u32>) {
    if indexes.contains_key(&mark_id()) {
        let mut name = Vec::new();
        write_name(&mut name, SECTION);
        section(module, 0, name);
    }
}

impl Emitter<'_> {
    /// Whether the host of this module reports missing memory.
    pub(super) fn checks_host_memory(&self) -> bool {
        self.function_indexes.contains_key(&mark_id())
    }

    /// Fails `site` if the condition on the stack holds: through its own exit in
    /// the cleanup plan, or as an operation that has none.
    pub(super) fn fail_without_memory_if(&mut self, site: &ExpressionId) -> Result<(), Diagnostic> {
        let planned = (self.cleanup_plan)
            .operation_failure_exit(site, self.lexical_resume)
            .is_some();
        if !planned {
            return self.fail_unplanned_if(STATUS, site);
        }
        let previous = self.failure_expression.replace(site.clone());
        let failed = self.fail_if(STATUS);
        self.failure_expression = previous;
        failed
    }

    /// Fails `site` if its import made no value for `local`.
    pub(super) fn memory_guard(
        &mut self,
        local: u32,
        site: &ExpressionId,
    ) -> Result<(), Diagnostic> {
        if !self.checks_host_memory() {
            return Ok(());
        }
        self.output.push(0x20);
        write_u32(self.output, local);
        self.output.push(0x50); // i64.eqz
        self.fail_without_memory_if(site)
    }

    /// Whether `op` changes a buffer that it takes. Such a call can fail without
    /// memory for a copy of a shared buffer, which its owner then still holds. So
    /// the transfer follows the check.
    pub(super) fn takes_buffer_late(&self, op: ByteOp) -> bool {
        self.checks_host_memory()
            && matches!(
                op,
                ByteOp::Set | ByteOp::Set5 | ByteOp::Set1Or5 | ByteOp::Set1Or6Or48
            )
    }

    /// The status of a join that made no text, chosen while the lengths of its
    /// operands are known: too long, or no memory.
    pub(super) fn select_join_failure(&mut self, local: u32, values: &[Value]) {
        self.output.push(0x20);
        write_u32(self.output, local);
        self.output.extend([0x50, 0x04, 0x40]); // i64.eqz, if
        self.output.push(0x41);
        write_i64(self.output, i64::from(STATUS_TEXT_LIMIT));
        self.output.push(0x41);
        write_i64(self.output, i64::from(STATUS));
        for value in values {
            self.get_scalar(value);
            self.output.extend([0xa7, 0xad]); // the low 32 bits are the length
        }
        self.output.extend([0x7c, 0x42]); // i64.add, i64.const
        write_i64(self.output, crate::string_ops::MAX_TEXT_BYTES as i64);
        self.output.extend([0x56, 0x1b, 0x21]); // i64.gt_u, select, local.set
        write_u32(self.output, self.plan.status);
        self.output.push(0x0b);
    }

    /// Fails the join `expression` with the status that [`Self::select_join_failure`]
    /// chose.
    pub(super) fn fail_join(
        &mut self,
        local: u32,
        expression: &ExpressionId,
    ) -> Result<(), Diagnostic> {
        self.output.push(0x20);
        write_u32(self.output, local);
        self.output.extend([0x50, 0x04, 0x40]); // i64.eqz, if
        self.emit_failure_cleanup(expression, StatusLane::OperationFailure)?;
        self.output.push(0x0c);
        write_u32(
            self.output,
            self.control_depth + self.status_exit_extra_depth,
        );
        self.output.push(0x0b);
        Ok(())
    }
}
