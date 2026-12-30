//! Admission of the checked bounded affine countdown shape.

use crate::ast::BinaryOp;
use crate::hir::{
    OwnershipMode, ResolvedExpr, ResolvedExprKind as E, ResolvedFunction, ResolvedStatement as S,
    ResolvedType, ValueId,
};

fn literal(expr: &ResolvedExpr) -> Option<u64> {
    if expr.ty != ResolvedType::I64 || expr.ownership != OwnershipMode::Value {
        return None;
    }
    match expr.kind {
        E::Int(n) if n >= 0 => Some(n as u64),
        _ => None,
    }
}

fn place(expr: &ResolvedExpr, id: &ValueId) -> bool {
    expr.ty == ResolvedType::I64
        && expr.ownership == OwnershipMode::Value
        && matches!(&expr.kind, E::Place(p) if p.root == *id && p.projections.is_empty())
}

pub(super) fn recognize<'a>(
    f: &'a ResolvedFunction,
    condition: &ResolvedExpr,
    body: &ResolvedExpr,
) -> Option<(&'a ValueId, &'a ValueId, u64, u64, u64)> {
    let [param] = f.params.as_slice() else {
        return None;
    };
    if param.ty != ResolvedType::I64
        || param.ownership != OwnershipMode::Value
        || f.return_type != ResolvedType::I64
        || !f.effects.is_empty()
        || f.yields.is_some()
        || !f.requires.is_empty()
        || !f.ensures.is_empty()
        || !super::super::scoped_pair::bounded_fold(f, param)
    {
        return None;
    }
    let E::Block { statements, .. } = &f.body.kind else {
        return None;
    };
    let [S::Let {
        binding: a,
        value: av,
        ..
    }, S::Let {
        binding: b,
        value: bv,
        ..
    }, S::While {
        condition: actual_condition,
        body: actual_body,
        ..
    }] = statements.as_slice()
    else {
        return None;
    };
    if condition != actual_condition.as_ref() || body != actual_body.as_ref() {
        return None;
    }
    let (acc, counter, count) = if place(av, &param.id) {
        (&a.id, &b.id, literal(bv)?)
    } else if place(bv, &param.id) {
        (&b.id, &a.id, literal(av)?)
    } else {
        return None;
    };
    let E::Block { statements, .. } = &body.kind else {
        return None;
    };
    let [S::Assign { .. }, S::Assign { value: update, .. }] = statements.as_slice() else {
        return None;
    };
    let E::Binary {
        op: BinaryOp::Rem,
        left: sum,
        right: modulus,
    } = &update.kind
    else {
        return None;
    };
    let E::Binary {
        op: BinaryOp::Add,
        left: product,
        right: offset,
    } = &sum.kind
    else {
        return None;
    };
    let E::Binary {
        op: BinaryOp::Mul,
        left: factor,
        right: multiplier,
    } = &product.kind
    else {
        return None;
    };
    if !place(factor, acc) || !place(offset, counter) {
        return None;
    }
    let multiplier = literal(multiplier)?;
    let modulus = literal(modulus)?;
    if modulus == 0 || modulus > (1u64 << 32) {
        return None;
    }
    let maximum = (modulus - 1)
        .checked_mul(multiplier)?
        .checked_add(count.saturating_sub(1))?;
    if maximum > i64::MAX as u64 {
        return None;
    }
    Some((acc, counter, count, multiplier, modulus))
}
