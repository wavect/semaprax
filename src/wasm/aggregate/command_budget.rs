//! Private counters for an explicitly selected Line v1 command.
//! The first 16 globals have their usual ABI. A fresh wrapper invocation
//! clears all counters and the public denial marker before any user code.
use super::*;

pub(in crate::wasm) type Limits = [crate::hosted_interpreter::EffectLimit; 4];
const BASE: u32 = 16;
const DENIED: u32 = BASE + 4;

pub(super) fn globals(out: &mut Vec<u8>) {
    for _ in 0..4 {
        out.extend([I64, 1, 0x42, 0, 0x0b]);
    }
    out.extend([I32, 1, 0x41, 0, 0x0b]);
}

pub(super) fn export(out: &mut Vec<u8>) {
    write_name(out, "__spx_command_budget_status_v1");
    out.push(0x03);
    write_u32(out, DENIED);
}

pub(in crate::wasm) fn reset(out: &mut Vec<u8>) {
    for global in BASE..DENIED {
        out.extend([0x42, 0, 0x24]);
        write_u32(out, global);
    }
    set_marker(out, 0);
}

fn set_marker(out: &mut Vec<u8>, code: u32) {
    out.push(0x41);
    write_i64(out, i64::from(code));
    out.push(0x24);
    write_u32(out, DENIED);
}

// Low four codes denote excess, high four a shortfall. The status local
// guards each test so an earlier failure (including a minimum) stays sticky.
pub(in crate::wasm) fn finish(out: &mut Vec<u8>, limits: Limits, status: u32) {
    for (index, limit) in limits.iter().enumerate() {
        if limit.minimum == 0 {
            continue;
        }
        out.push(0x20);
        write_u32(out, status);
        out.extend([0x45, 0x23]); // status == 0, global.get
        write_u32(out, BASE + index as u32);
        out.push(0x42);
        write_i64(out, limit.minimum as i64);
        out.extend([0x54, 0x71, 0x04, 0x40]); // i64.lt_u, i32.and, if
        set_marker(out, 5 + index as u32);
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
        let Some(limits) = self.command_limits else {
            return Ok(());
        };
        let maximum = limits[index].maximum.unwrap_or(u64::MAX);
        let global = BASE + index as u32;
        self.output.push(0x23);
        write_u32(self.output, global);
        self.output.push(0x42);
        write_i64(self.output, maximum as i64);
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
