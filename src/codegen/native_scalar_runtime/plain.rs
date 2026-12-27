//! A sufficient condition for omitting the operation-meaning table. Ordinary
//! validation and native resource checks have already succeeded. No source
//! identity, name, or unchecked AST is authority for this choice.
use crate::hir::{
    DeclarationId, OwnershipMode, ResolvedExpr, ResolvedExprKind as E, ResolvedProgram,
    ResolvedType as T,
};

fn scalar(ty: &T) -> bool {
    matches!(ty, T::I64 | T::Bool)
}

// Bounded depth, no auxiliary heap, no call graph search. Follow only
// physical children. A call may name the immediately preceding definition
// in source order. No expression in this grammar creates a local or owner.
fn expression(expr: &ResolvedExpr, previous: Option<&DeclarationId>, depth: u8) -> bool {
    use crate::ast::BinaryOp::{Add, Div, Mul, Rem, Sub};
    if depth == 0 || !scalar(&expr.ty) || expr.ownership != OwnershipMode::Value {
        return false;
    }
    let child = |e: &ResolvedExpr| expression(e, previous, depth - 1);
    match &expr.kind {
        E::Int(_) | E::Bool(_) => true,
        E::Place(place) => place.projections.is_empty(),
        E::Block { statements, tail } => statements.is_empty() && child(tail),
        E::Binary {
            op: Add | Sub | Mul | Div | Rem,
            left,
            right,
        } => child(left) && child(right),
        E::Call {
            callee,
            type_arguments,
            instance: None,
            args,
        } => type_arguments.is_empty() && previous == Some(callee) && args.iter().all(child),
        _ => false,
    }
}

pub(super) fn eligible(program: &ResolvedProgram) -> bool {
    if !program.permits.is_empty()
        || !program.agents.is_empty()
        || !program.interfaces.is_empty()
        || !program.function_templates.is_empty()
        || !program.function_instances.is_empty()
        || !matches!(program.types.as_slice(), [option, result]
            if option.id.as_str() == crate::prelude::OPTION_ID
            && result.id.as_str() == crate::prelude::RESULT_ID)
        || !program
            .functions
            .last()
            .is_some_and(|f| f.id == program.entrypoint)
    {
        return false;
    }
    program.functions.iter().enumerate().all(|(i, f)| {
        let previous = i.checked_sub(1).map(|j| &program.functions[j]);
        previous.is_none_or(|p| p.span.end <= f.span.start)
            && f.span.start < f.span.end
            && f.effects.is_empty()
            && f.yields.is_none()
            && f.requires.is_empty()
            && f.ensures.is_empty()
            && scalar(&f.return_type)
            && f.params
                .iter()
                .all(|p| scalar(&p.ty) && p.ownership == OwnershipMode::Value)
            && expression(&f.body, previous.map(|p| &p.id), 16)
    })
}
