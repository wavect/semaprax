//! Evaluate bounded length and byte entries in one replayed Kernel-0 program.
//! The individual adapters retain their input checks and output policies.
use std::ops::RangeInclusive;

use super::eval::eval_program;
use super::reify::Refusal;
use super::term::{KernelFn, KernelProgram};
use super::value::Value;

pub(super) const SCALAR_BYTE: &str = "format.render-byte";
pub(super) const OPERATOR_BYTE: &str = "format.operator-render-byte";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RendererRefusal {
    InvalidScalar,
    InvalidOpcode,
    Profile,
    MissingEntry,
    Evaluation,
    InvalidLength,
    InvalidByte,
}

impl From<Refusal> for RendererRefusal {
    fn from(_: Refusal) -> Self {
        Self::Profile
    }
}

fn integer(
    program: &KernelProgram,
    entry: &KernelFn,
    args: &[Value],
) -> Result<i64, RendererRefusal> {
    match eval_program(program, entry, args) {
        Ok(Value::Int(value)) => Ok(value),
        Ok(Value::Bool(_)) | Err(_) => Err(RendererRefusal::Evaluation),
    }
}

/// Keep the byte entry borrowed only for this invocation. Lookup follows
/// length validation so an invalid length still wins over a missing byte entry.
pub(super) struct ByteLane<'a> {
    program: &'a KernelProgram,
    entry: &'a KernelFn,
    value: Value,
    length: usize,
}

impl<'a> ByteLane<'a> {
    pub(super) fn new(
        program: &'a KernelProgram,
        value: Value,
        length_id: &str,
        byte_id: &str,
        bounds: RangeInclusive<usize>,
    ) -> Result<Self, RendererRefusal> {
        let length_entry = program
            .function_text(length_id)
            .ok_or(RendererRefusal::MissingEntry)?;
        let length = usize::try_from(integer(program, length_entry, &[value])?)
            .map_err(|_| RendererRefusal::InvalidLength)?;
        if !bounds.contains(&length) {
            return Err(RendererRefusal::InvalidLength);
        }
        let entry = program
            .function_text(byte_id)
            .ok_or(RendererRefusal::MissingEntry)?;
        Ok(Self {
            program,
            entry,
            value,
            length,
        })
    }

    pub(super) fn len(&self) -> usize {
        self.length
    }

    pub(super) fn byte(&self, index: usize) -> Result<u8, RendererRefusal> {
        if index >= self.length {
            return Err(RendererRefusal::InvalidByte);
        }
        let byte = integer(
            self.program,
            self.entry,
            &[self.value, Value::Int(index as i64)],
        )?;
        u8::try_from(byte).map_err(|_| RendererRefusal::InvalidByte)
    }
}

pub(super) fn scalar_bytes(
    program: &KernelProgram,
    value: Value,
    bounds: RangeInclusive<usize>,
) -> Result<Vec<u8>, RendererRefusal> {
    let lane = ByteLane::new(program, value, "format.render-length", SCALAR_BYTE, bounds)?;
    let mut bytes = Vec::with_capacity(lane.len());
    for index in 0..lane.len() {
        bytes.push(lane.byte(index)?);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kernel_zero::canonical_bool_renderer::SOURCE;
    use crate::kernel_zero::reify::ReplayedTranslation;

    #[test]
    fn bounded_lane_checks_length_before_byte_lookup_and_rejects_the_past_end_index() {
        let component = ReplayedTranslation::derive(SOURCE, SCALAR_BYTE).unwrap();
        let program = component.program(SOURCE).unwrap();
        let lane = |entry, bounds| {
            ByteLane::new(
                program,
                Value::Bool(true),
                "format.render-length",
                entry,
                bounds,
            )
        };
        assert!(matches!(
            lane("absent", 1..=3),
            Err(RendererRefusal::InvalidLength)
        ));
        assert!(matches!(
            lane("absent", 4..=4),
            Err(RendererRefusal::MissingEntry)
        ));
        let valid = lane(SCALAR_BYTE, 4..=4).unwrap();
        assert_eq!(valid.byte(3), Ok(b'e'));
        assert_eq!(valid.byte(4), Err(RendererRefusal::InvalidByte));
    }
}
