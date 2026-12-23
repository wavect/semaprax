//! Private counters for an explicitly selected Line v1 command.
//! The first 16 globals have their usual ABI. A fresh wrapper invocation
//! clears all counters and the public denial marker before any user code.
use super::*;
pub(super) use crate::hosted_interpreter::HostedCommandBudget as Budget;
use crate::wasm::{local_get, local_set};

const BASE: u32 = 16;
const DENIED: u32 = BASE + 4;

const CEILINGS: u32 = DENIED + 1;

pub(super) fn global_count(budget: &Budget) -> u32 {
    CEILINGS + if budget.functions.is_empty() { 0 } else { 4 }
}

pub(super) fn globals(out: &mut Vec<u8>, budget: &Budget) {
    for _ in 0..4 {
        out.extend([I64, 1, 0x42, 0, 0x0b]);
    }
    out.extend([I32, 1, 0x41, 0, 0x0b]);
    for _ in CEILINGS..global_count(budget) {
        out.extend([I64, 1, 0x42, 0, 0x0b]);
    }
}

pub(super) fn export(out: &mut Vec<u8>) {
    write_name(out, "__spx_command_budget_status_v1");
    out.push(0x03);
    write_u32(out, DENIED);
}

pub(in crate::wasm) fn reset(out: &mut Vec<u8>, budget: &Budget) {
    for global in BASE..DENIED {
        out.extend([0x42, 0, 0x24]);
        write_u32(out, global);
    }
    set_marker(out, 0);
    if !budget.functions.is_empty() {
        for (index, limit) in budget.invocation.as_array().iter().enumerate() {
            out.push(0x42);
            write_i64(out, limit.maximum.unwrap_or(u64::MAX) as i64);
            out.push(0x24);
            write_u32(out, CEILINGS + index as u32);
        }
    }
}

fn set_marker(out: &mut Vec<u8>, code: u32) {
    out.push(0x41);
    write_i64(out, i64::from(code));
    out.push(0x24);
    write_u32(out, DENIED);
}

// Low four codes denote excess, high four a shortfall. The status local
// guards each test so an earlier failure (including a minimum) stays sticky.
pub(in crate::wasm) fn finish(out: &mut Vec<u8>, budget: &Budget, status: u32) {
    for (index, limit) in budget.invocation.as_array().iter().enumerate() {
        check_minimum(out, status, index as u32, limit.minimum, None);
    }
}

fn check_minimum(out: &mut Vec<u8>, status: u32, index: u32, minimum: u64, start: Option<u32>) {
    if minimum == 0 {
        return;
    }
    local_get(out, status);
    out.extend([0x45, 0x23]); // status == 0, global.get
    write_u32(out, BASE + index);
    if let Some(start) = start {
        local_get(out, start);
        out.push(0x7d); // i64.sub
    }
    out.push(0x42);
    write_i64(out, minimum as i64);
    out.extend([0x54, 0x71, 0x04, 0x40]); // i64.lt_u, i32.and, if
    set_marker(out, 5 + index);
    out.extend([0x41, 0x7f]); // -1
    local_set(out, status);
    out.push(0x0b);
}

// Each active frame has consumed exactly (invocation count - entry count).
// The tightest absolute ceiling therefore checks every active maximum with
// one comparison. Locals belong to a dynamic call, including recursive calls.
#[derive(Default)]
pub(super) struct Frame {
    effects: Vec<FrameEffect>,
}

struct FrameEffect {
    index: u32,
    start: Option<(u32, u64)>,
    saved_ceiling: Option<(u32, u64)>,
}

impl Frame {
    pub(super) fn plan(
        plan: &mut FunctionPlan,
        function: &ResolvedFunction,
        budget: Option<&Budget>,
    ) -> Result<Self, Diagnostic> {
        let mut frame = Self::default();
        let scope = crate::interpreter::hosted_budget::scope_id(function);
        let Some(limits) = budget.and_then(|b| b.functions.get(scope)) else {
            return Ok(frame);
        };
        let params = plan.result_out;
        for (index, limit) in limits.as_array().iter().enumerate() {
            let start = if limit.minimum > 0 {
                Some((plan.add_local(params, I64)?, limit.minimum))
            } else {
                None
            };
            let saved_ceiling = if let Some(maximum) = limit.maximum {
                Some((plan.add_local(params, I64)?, maximum))
            } else {
                None
            };
            frame.effects.push(FrameEffect {
                index: index as u32,
                start,
                saved_ceiling,
            });
        }
        Ok(frame)
    }

    pub(super) fn enter(&self, out: &mut Vec<u8>) {
        for effect in &self.effects {
            let counter = BASE + effect.index;
            let ceiling = CEILINGS + effect.index;
            if let Some((start, _)) = effect.start {
                out.push(0x23);
                write_u32(out, counter);
                local_set(out, start);
            }
            if let Some((saved, maximum)) = effect.saved_ceiling {
                // Invariant: counter <= ceiling. Tighten only if the new
                // allowance is smaller than the remaining one, so even an
                // unsigned maximum of 2^64-1 cannot overflow the addition.
                out.push(0x23);
                write_u32(out, ceiling);
                out.push(0x22); // local.tee
                write_u32(out, saved);
                out.push(0x23);
                write_u32(out, counter);
                out.extend([0x7d, 0x42]); // i64.sub, i64.const
                write_i64(out, maximum as i64);
                out.extend([0x56, 0x04, 0x40, 0x23]); // i64.gt_u, if, global.get
                write_u32(out, counter);
                out.push(0x42);
                write_i64(out, maximum as i64);
                out.extend([0x7c, 0x24]); // i64.add, global.set
                write_u32(out, ceiling);
                out.push(0x0b);
            }
        }
    }

    // Only the normal path reaches this point, after cleanup and before
    // publishing the scalar result. A denial joins the common function exit.
    pub(super) fn check_minima(&self, out: &mut Vec<u8>, status: u32) {
        for effect in &self.effects {
            if let Some((start, minimum)) = effect.start {
                check_minimum(out, status, effect.index, minimum, Some(start));
            }
        }
        if self.effects.iter().any(|effect| effect.start.is_some()) {
            local_get(out, status);
            out.extend([0x0d, 0]); // br_if to the shared epilogue
        }
    }

    pub(super) fn restore(&self, out: &mut Vec<u8>) {
        for effect in &self.effects {
            if let Some((saved, _)) = effect.saved_ceiling {
                local_get(out, saved);
                out.push(0x24);
                write_u32(out, CEILINGS + effect.index);
            }
        }
    }
}

// Test each rule in interpreter order. Length globals are unsigned i32, so
// extend before adding or comparing: even usize::MAX remains representable.
pub(in crate::wasm) fn finish_publication(
    out: &mut Vec<u8>,
    policy: &crate::hosted_interpreter::HostedPublicationPolicy,
    status: u32,
) {
    let stdout = super::super::host_output::COMMAND_STDOUT_GLOBALS.staged_length;
    let stderr = super::super::host_output::COMMAND_STDERR_GLOBALS.staged_length;
    let rules = [
        (!policy.allow_stdout).then_some((stdout, None, 0usize, 9)),
        (!policy.allow_stderr).then_some((stderr, None, 0usize, 10)),
        policy.max_stdout_bytes.map(|max| (stdout, None, max, 11)),
        policy.max_stderr_bytes.map(|max| (stderr, None, max, 12)),
        policy
            .max_total_bytes
            .map(|max| (stdout, Some(stderr), max, 13)),
    ];
    for (first, second, maximum, marker) in rules.into_iter().flatten() {
        out.push(0x20);
        write_u32(out, status);
        out.extend([0x45, 0x23]); // status == 0; global.get
        write_u32(out, first);
        out.push(0xad); // i64.extend_i32_u
        if let Some(second) = second {
            out.push(0x23);
            write_u32(out, second);
            out.extend([0xad, 0x7c]); // extend and i64.add
        }
        out.push(0x42);
        write_i64(out, maximum as u64 as i64);
        out.extend([0x56, 0x71, 0x04, 0x40]); // i64.gt_u, and, if
        set_marker(out, marker);
        out.extend([0x41, 0x7f, 0x21]); // -1
        write_u32(out, status);
        out.push(0x0b);
    }
}

impl Emitter<'_> {
    pub(super) fn charge_command(
        &mut self,
        expr: &ExpressionId,
        index: usize,
    ) -> Result<(), Diagnostic> {
        let Some(budget) = self.command_limits else {
            return Ok(());
        };
        let global = BASE + index as u32;
        self.output.push(0x23);
        write_u32(self.output, global);
        if budget.functions.is_empty() {
            let maximum = budget.invocation.as_array()[index]
                .maximum
                .unwrap_or(u64::MAX);
            self.output.push(0x42);
            write_i64(self.output, maximum as i64);
        } else {
            self.output.push(0x23);
            write_u32(self.output, CEILINGS + index as u32);
        }
        self.output.extend([0x5a, 0x04, 0x40]); // i64.ge_u, if
        set_marker(self.output, index as u32 + 1);
        self.output.extend([0x0b, 0x23]);
        write_u32(self.output, DENIED);
        self.emit_command_failure_if(
            expr,
            super::super::host_output::COMMAND_STDOUT_GLOBALS,
            super::super::host_output::COMMAND_STDERR_GLOBALS,
        )?;
        self.output.push(0x23);
        write_u32(self.output, global);
        self.output.extend([0x42, 1, 0x7c, 0x24]); // +1, global.set
        write_u32(self.output, global);
        Ok(())
    }
}
