//! How many of the 256 call frames one activation of a function takes.
//!
//! A native frame lives on the host stack, so 256 calls of a function with
//! thousands of locals can need more than the host has. This one estimate
//! decides how many frames such a function counts for. The interpreter, native
//! C11 and both Core Wasm emitters read it, so the engines refuse the same call
//! and none of them asks the host how large its stack is.
//!
//! See docs/SELF-TAIL-CALLS-V1.md, "Functions with a large frame".

use super::{
    function_value, DeclarationIndex, ResolvedExpr, ResolvedExprKind, ResolvedFunction,
    ResolvedMatchPattern, ResolvedRecordMatchFieldPattern, ResolvedRecordMatchPatternField,
    ResolvedStatement, ResolvedType,
};

/// Estimated frame bytes that count as one frame: 256 of them are 6 MiB, which
/// leaves a quarter of an 8 MiB host stack to the host and the runtime.
pub(crate) const UNIT_BYTES: u64 = 24 * 1024;
/// The call-depth limit of every engine. A larger function still runs once.
const MAX_UNITS: u64 = crate::interpreter::MAX_CALL_DEPTH as u64;
/// The liveness flag and alignment that go with one stored value.
const SLOT_BYTES: u64 = 8;
/// An owned or borrowed carrier: pointer, length, identity.
const CARRIER_BYTES: u64 = 24;
/// The `Vec` carrier also keeps its capacity, generation and authority, and has
/// one entry of as many bytes in the native table of live vectors.
const VEC_BYTES: u64 = 96;
/// Bounds one type traversal. Such a value is refused elsewhere long before.
const MAX_TYPE_NODES: u32 = 4_096;

/// Frames one activation of `function` takes, from 1 to 256.
pub(crate) fn call_units(declarations: &DeclarationIndex, function: &ResolvedFunction) -> u32 {
    let slot = |ty: &ResolvedType| slot_bytes(declarations, ty);
    let mut bytes = function
        .params
        .iter()
        .map(|param| slot(&param.ty))
        .fold(slot(&function.return_type), u64::saturating_add);
    function_value::walk(function, |expression| {
        bytes = bytes.saturating_add(expression_bytes(expression, &slot));
    });
    u32::try_from(bytes.div_ceil(UNIT_BYTES).clamp(1, MAX_UNITS)).expect("at most 256 units")
}

/// Stack storage one expression adds: its result, and what it binds.
fn expression_bytes(expression: &ResolvedExpr, slot: &impl Fn(&ResolvedType) -> u64) -> u64 {
    let bindings = |statements: &[ResolvedStatement]| {
        statements
            .iter()
            .map(|statement| match statement {
                ResolvedStatement::Let { binding, .. } => slot(&binding.ty),
                _ => 0,
            })
            .fold(0, u64::saturating_add)
    };
    let result = slot(&expression.ty);
    let bound = match &expression.kind {
        ResolvedExprKind::Int(_)
        | ResolvedExprKind::Int32(_)
        | ResolvedExprKind::Uint32(_)
        | ResolvedExprKind::Char(_)
        | ResolvedExprKind::Uint8(_)
        | ResolvedExprKind::Usize(_)
        | ResolvedExprKind::Float32(_)
        | ResolvedExprKind::Float64(_)
        | ResolvedExprKind::Bool(_) => return 0,
        // A scalar place is read where it is used.
        ResolvedExprKind::Place(_) if super::is_scalar_resolved_type(&expression.ty) => return 0,
        ResolvedExprKind::Block { statements, .. } => bindings(statements),
        // Each push takes and returns the vector.
        ResolvedExprKind::VecConstructor {
            count, statements, ..
        } => bindings(statements).saturating_add(
            result
                .saturating_mul(3)
                .saturating_mul(u64::from(*count) + 1),
        ),
        ResolvedExprKind::Match { arms, .. } => arms
            .iter()
            .map(|arm| pattern_bytes(&arm.pattern, slot))
            .fold(0, u64::saturating_add),
        _ => 0,
    };
    result.saturating_add(bound)
}

fn pattern_bytes(pattern: &ResolvedMatchPattern, slot: &impl Fn(&ResolvedType) -> u64) -> u64 {
    match pattern {
        ResolvedMatchPattern::Variant { fields, .. } => fields
            .iter()
            .map(|field| slot(&field.binding.ty))
            .fold(0, u64::saturating_add),
        ResolvedMatchPattern::Record { fields, .. } => record_bytes(fields, slot),
        ResolvedMatchPattern::Binding(binding) => slot(&binding.ty),
        ResolvedMatchPattern::Wildcard
        | ResolvedMatchPattern::Literal(_)
        | ResolvedMatchPattern::Or(_) => 0,
    }
}

fn record_bytes(
    fields: &[ResolvedRecordMatchPatternField],
    slot: &impl Fn(&ResolvedType) -> u64,
) -> u64 {
    fields
        .iter()
        .map(|field| match &field.pattern {
            ResolvedRecordMatchFieldPattern::Binding(binding) => slot(&binding.ty),
            ResolvedRecordMatchFieldPattern::Wildcard => 0,
            ResolvedRecordMatchFieldPattern::Record { fields, .. } => record_bytes(fields, slot),
        })
        .fold(0, u64::saturating_add)
}

/// Bytes of one stored value with its liveness flag; nothing for no value.
fn slot_bytes<'t>(declarations: &'t DeclarationIndex, ty: &'t ResolvedType) -> u64 {
    let mut bytes = 0_u64;
    let mut pending = vec![ty];
    for _ in 0..MAX_TYPE_NODES {
        let Some(ty) = pending.pop() else { break };
        bytes = bytes.saturating_add(match ty {
            ResolvedType::Never | ResolvedType::Unit => 0,
            ResolvedType::I64
            | ResolvedType::I32
            | ResolvedType::U32
            | ResolvedType::Char
            | ResolvedType::U8
            | ResolvedType::Usize
            | ResolvedType::F32
            | ResolvedType::F64
            | ResolvedType::Bool => 8,
            // Every call path already has its own bound on inline array bytes.
            ResolvedType::ArrayU8(_) => 0,
            ResolvedType::Nominal {
                declaration,
                arguments,
            } => {
                // A field of a generic type may be one of its parameters.
                let concrete = |field: &'t ResolvedType| match field {
                    ResolvedType::TypeParameter { index, .. } => {
                        arguments.get(*index as usize).unwrap_or(field)
                    }
                    _ => field,
                };
                if declaration.as_str() == crate::prelude::VEC_ID {
                    VEC_BYTES
                } else if let Some(fields) = declarations.record_fields(declaration) {
                    pending.extend(fields.iter().map(|field| concrete(&field.ty)));
                    0
                } else if let Some(cases) = declarations.variant_cases(declaration) {
                    // Counts every case: the engines may keep them side by side.
                    pending.extend(cases.iter().flat_map(|case| &case.fields).map(|field| {
                        concrete(crate::recursive_variants::fact_type(
                            declarations,
                            &field.ty,
                        ))
                    }));
                    8
                } else {
                    CARRIER_BYTES
                }
            }
            ResolvedType::TypeParameter { .. } => 0,
            _ => CARRIER_BYTES,
        });
    }
    if bytes == 0 {
        0
    } else {
        bytes + SLOT_BYTES
    }
}
