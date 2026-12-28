//! Resolved parameter signatures carried by iterative cleanup call frames.
//!
//! Authored and generic targets are read-only program inventory and stay
//! borrowed. Literal formatting uses checked arguments, and byte_len and
//! byte_get borrow the compiler signature from the operation tag. Other
//! intrinsic signatures stay owned with their resolver checks intact.
use std::borrow::Cow;
use std::fmt::Display;
use std::mem::size_of;

use crate::diagnostic::Diagnostic;
use crate::hir::{
    DeclarationId, FunctionInstanceId, OwnershipMode, ResolvedExpr, ResolvedParam, ResolvedProgram,
    ResolvedType,
};

use super::plan_error;

pub(super) type CallParams<'a> = Cow<'a, [ResolvedParam]>;

pub(super) enum FrameParams<'a> {
    Standard(CallParams<'a>),
    Literal(&'a [ResolvedExpr]),
    Byte(crate::byte_ops::ByteOp),
}

// Keep the extra tag in the existing Cow niche on each supported target.
const _: () = assert!(size_of::<FrameParams<'_>>() == size_of::<CallParams<'_>>());

impl<'a> FrameParams<'a> {
    fn charge_ids(operation: &str, count: usize) {
        use crate::bounded_output::{active_limit, active_refused, reserve_active};
        use std::fmt::{self, Write};

        // Only ValueId::intrinsic_parameter used HIR's budgeted format!; the
        // synthetic name was ordinary formatting. Preserve each ID's writes,
        // ending just that ID on a floor refusal and respecting sticky overflow.
        struct Charge;
        impl Write for Charge {
            fn write_str(&mut self, text: &str) -> fmt::Result {
                if !active_refused() && reserve_active(text.len()) {
                    Ok(())
                } else {
                    Err(fmt::Error)
                }
            }
        }
        if active_limit().is_some() {
            for index in 0..count {
                let _ = write!(Charge, "{operation}.param.{index}");
            }
        }
    }

    pub(super) fn literal(args: &'a [ResolvedExpr]) -> Self {
        Self::charge_ids(crate::literal_format::ID, args.len());
        Self::Literal(args)
    }

    pub(super) fn byte(op: crate::byte_ops::ByteOp) -> Self {
        use crate::byte_ops::ByteOp;
        #[cfg(test)]
        if super::call_parameter_tests::byte_frames::previous_selected() {
            return Self::Standard(Cow::Owned(crate::byte_ops::resolved_params(op)));
        }
        match op {
            ByteOp::Len | ByteOp::Get => {
                Self::charge_ids(op.id(), op.arity());
                Self::Byte(op)
            }
            _ => Self::Standard(Cow::Owned(crate::byte_ops::resolved_params(op))),
        }
    }

    pub(super) fn owner_count(&self) -> usize {
        match self {
            Self::Standard(params) => params
                .iter()
                .filter(|param| param.ownership == OwnershipMode::Own)
                .count(),
            Self::Byte(op) => (0..op.arity())
                .filter(|&index| op.param_ownership(index) == OwnershipMode::Own)
                .count(),
            Self::Literal(args) => args
                .iter()
                .filter(|arg| arg.ty == ResolvedType::String)
                .count(),
        }
    }

    pub(super) fn ownership(&self, index: usize) -> OwnershipMode {
        match self {
            Self::Standard(params) => params[index].ownership,
            Self::Byte(op) => op.param_ownership(index),
            Self::Literal(args) if args[index].ty == ResolvedType::String => OwnershipMode::Own,
            Self::Literal(_) => OwnershipMode::Value,
        }
    }

    pub(super) fn ty(&self, index: usize) -> &ResolvedType {
        match self {
            Self::Standard(params) => &params[index].ty,
            Self::Byte(op) => &op.param_types()[index],
            Self::Literal(args) => &args[index].ty,
        }
    }

    #[cfg(test)]
    pub(super) fn owned_capacity(&self) -> usize {
        match self {
            Self::Standard(params) => owned_capacity(params),
            Self::Literal(_) | Self::Byte(_) => 0,
        }
    }
}

/// Borrow the exact parameter inventory of an authored or generic target,
/// refusing an unknown target or an argument count that differs from it.
pub(super) fn authored<'p>(
    program: &'p ResolvedProgram,
    callee: &DeclarationId,
    instance: Option<&FunctionInstanceId>,
    arity: usize,
    call: impl Display,
) -> Result<CallParams<'p>, Diagnostic> {
    let target = program
        .resolve_call_target(callee, instance)
        .ok_or_else(|| plan_error(format!("unknown cleanup call target `{callee}`")))?;
    if target.params.len() != arity {
        return Err(plan_error(format!(
            "cleanup call `{call}` has inconsistent arity"
        )));
    }
    Ok(Cow::Borrowed(&target.params[..]))
}

/// Heap bytes a call frame owns for its signature: nothing when borrowed.
#[cfg(test)]
pub(super) fn owned_capacity(params: &CallParams<'_>) -> usize {
    match params {
        Cow::Borrowed(_) => 0,
        Cow::Owned(owned) => {
            owned.capacity() * size_of::<ResolvedParam>()
                + owned
                    .iter()
                    .map(super::resolved_param_owned_capacity)
                    .sum::<usize>()
        }
    }
}
