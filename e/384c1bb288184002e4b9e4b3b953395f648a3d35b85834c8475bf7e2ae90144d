//! Independent recursive record-destructure replay inventory.
//! It does not call or share construction's derivation.

use std::collections::{BTreeMap, VecDeque};

use crate::diagnostic::Diagnostic;
use crate::hir::{
    DeclarationId, OwnershipMode, ResolvedExpr, ResolvedExprKind, ResolvedFunction,
    ResolvedMatchArm, ResolvedMatchMode, ResolvedMatchPattern, ResolvedRecordMatchFieldPattern,
    ResolvedRecordMatchPatternField, ResolvedType, ValueId,
};

pub(super) mod update;

const DEPTH_LIMIT: usize = 64;
const OWNED_LEAF_LIMIT: usize = 256;
const FIELD_WORK_LIMIT: usize = 4_096;

pub(super) fn admits_owned_match_result(
    program: &dyn crate::cleanup::ReplayContext,
    function: &ResolvedFunction,
    expression: &ResolvedExpr,
    scrutinee: &ResolvedExpr,
    arms: &[ResolvedMatchArm],
) -> bool {
    // Twin of the builder's owned `string` join: every arm yields one owned
    // `string` leaf, whatever the scrutinee, or leaves through an exit, whose
    // paths carry no value to the join. Without an exit all arms must yield.
    if expression.ty == ResolvedType::String && expression.ownership == OwnershipMode::Own {
        let yields = |arm: &ResolvedMatchArm| {
            arm.value.ty == ResolvedType::String && arm.value.ownership == OwnershipMode::Own
        };
        return arms.iter().any(yields)
            && arms
                .iter()
                .all(|arm| yields(arm) || arm.value.ty == ResolvedType::Never);
    }
    // Twin of the builder's join of any other single owner handle, which a
    // by-value match alone yields: the same rule as for `string`.
    if matches!(
        expression.kind,
        ResolvedExprKind::Match {
            mode: ResolvedMatchMode::Value,
            ..
        }
    ) && expression.ownership == OwnershipMode::Own
        && crate::hir::collection_outcome::arm_owner_leaf(program.declarations(), &expression.ty)
    {
        let yields = |arm: &ResolvedMatchArm| {
            arm.value.ty == expression.ty && arm.value.ownership == OwnershipMode::Own
        };
        return arms.iter().any(yields)
            && arms
                .iter()
                .all(|arm| yields(arm) || arm.value.ty == ResolvedType::Never);
    }
    if crate::hir::collection_outcome::match_join(program.declarations(), expression) {
        return expression.ownership == OwnershipMode::Own;
    }
    if let ResolvedExprKind::Match { mode, .. } = expression.kind {
        if crate::hir::generic_variant::match_result(
            program,
            function,
            mode,
            &expression.ty,
            expression.ownership,
        ) {
            return expression.ownership == OwnershipMode::Own
                && !arms.is_empty()
                && arms.iter().all(|arm| {
                    arm.value.ty == expression.ty && arm.value.ownership == OwnershipMode::Own
                });
        }
    }
    let generic =
        crate::hir::bounded_owned_record_template_for_function(program, function).is_some();
    let ordinary = program
        .functions()
        .iter()
        .any(|item| item.id == function.id);
    if !generic && !ordinary {
        return false;
    }
    let ResolvedExprKind::Match { mode, .. } = &expression.kind else {
        return false;
    };
    let [arm] = arms else { return false };
    let ResolvedMatchPattern::Record {
        record, instance, ..
    } = &arm.pattern
    else {
        return false;
    };
    if ordinary
        && crate::hir::owned_record_subtree::independent_match_result(
            program.declarations(),
            expression,
        )
    {
        return true;
    }
    let ordinary_shape = ordinary
        && (crate::hir::is_admitted_nested_owned_byte_record(
            program.declarations(),
            &scrutinee.ty,
        ) || crate::hir::owned_text_record::runtime_admitted(
            &scrutinee.ty,
            program.declarations(),
        ))
        && (matches!(expression.ty, ResolvedType::Bytes | ResolvedType::String)
            || crate::map_ops::is_collection(&expression.ty)
            || crate::hir::owned_collection_record::vector(program.declarations(), &expression.ty)
            || crate::hir::is_admitted_nested_owned_byte_record(
                program.declarations(),
                &expression.ty,
            )
            || crate::hir::owned_text_record::runtime_admitted(
                &expression.ty,
                program.declarations(),
            ));
    *mode == ResolvedMatchMode::Own
        && expression.ty == arm.value.ty
        && expression.ownership == OwnershipMode::Own
        && scrutinee.ownership == OwnershipMode::Own
        && arm.value.ownership == OwnershipMode::Own
        && instance == &scrutinee.ty
        && matches!(&scrutinee.ty, ResolvedType::Nominal { declaration, .. }
            if declaration == record)
        && (ordinary_shape
            || (generic
                && crate::hir::is_admitted_nested_owned_byte_record(
                    program.declarations(),
                    &expression.ty,
                )))
}

pub(super) fn finish_owned_match_result(
    program: &dyn crate::cleanup::ReplayContext,
    function: &ResolvedFunction,
    expression: &ResolvedExpr,
    arm_value: &ResolvedExpr,
    paths: Vec<super::ExprSkeletonPath>,
    work: &mut super::SkeletonWork<'_, '_>,
) -> Result<Vec<super::ExprSkeletonPath>, Diagnostic> {
    if expression.ownership == OwnershipMode::Own
        && super::type_needs_drop(program, function, &expression.ty)?
    {
        let at = work.clone_owned(&arm_value.id, "match result transfer identity clone")?;
        super::transfer_completed_paths(
            function,
            paths,
            at,
            super::temporary_place(expression, work)?,
            "owned match result",
            work,
        )
    } else {
        Ok(paths)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct ExpectedBinding {
    pub(super) path: Vec<DeclarationId>,
    pub(super) binding: ValueId,
}

pub(super) struct ExpectedDestructure {
    pub(super) nested: bool,
    pub(super) bindings: Vec<ExpectedBinding>,
}

pub(super) fn contains_nested(
    index: &crate::hir::DeclarationIndex,
    root: &ResolvedType,
    fields: &[ResolvedRecordMatchPatternField],
) -> bool {
    fields.iter().any(|field| match &field.pattern {
        ResolvedRecordMatchFieldPattern::Record { .. } => true,
        ResolvedRecordMatchFieldPattern::Binding(binding) => {
            crate::hir::owned_record_subtree::candidate(binding)
                && crate::hir::owned_record_subtree::admitted(index, root, &binding.ty)
        }
        ResolvedRecordMatchFieldPattern::Wildcard => false,
    })
}

pub(super) fn function_contains(
    program: &dyn crate::cleanup::ReplayContext,
    function: &crate::hir::ResolvedFunction,
) -> bool {
    function
        .requires
        .iter()
        .any(|expr| super::expression_has_nested_record_destructure(program, expr))
        || function
            .ensures
            .iter()
            .any(|expr| super::expression_has_nested_record_destructure(program, expr))
        || super::expression_has_nested_record_destructure(program, &function.body)
}

struct Pending<'a> {
    record: &'a DeclarationId,
    instance: &'a ResolvedType,
    fields: &'a [ResolvedRecordMatchPatternField],
    prefix: Vec<DeclarationId>,
    ordinal_prefix: Vec<usize>,
    depth: usize,
}

pub(super) fn replay(
    program: &dyn crate::cleanup::ReplayContext,
    function: &crate::hir::ResolvedFunction,
    record: &DeclarationId,
    instance: &ResolvedType,
    fields: &[ResolvedRecordMatchPatternField],
    mode: ResolvedMatchMode,
) -> Result<ExpectedDestructure, Diagnostic> {
    #[cfg(test)]
    if let Some(result) = funded::replay(program, function, record, instance, fields, mode) {
        return result;
    }
    let mut queue = VecDeque::from([Pending {
        record,
        instance,
        fields,
        prefix: Vec::new(),
        ordinal_prefix: Vec::new(),
        depth: 1,
    }]);
    let mut nested = false;
    let mut field_work = 0usize;
    let mut bindings = BTreeMap::new();
    let mut non_byte_owned_terminal = false;

    while let Some(pending) = queue.pop_front() {
        if pending.depth > DEPTH_LIMIT {
            return Err(super::replay_error(
                function,
                "nested record destructure exceeds its replay depth bound",
            ));
        }
        let ResolvedType::Nominal {
            declaration,
            arguments,
        } = pending.instance
        else {
            return Err(super::replay_error(
                function,
                "nested record destructure replay has a non-nominal instance",
            ));
        };
        if declaration != pending.record {
            return Err(super::replay_error(
                function,
                "nested record destructure replay changes record identity",
            ));
        }
        let declarations = program
            .declarations()
            .record_fields(pending.record)
            .ok_or_else(|| {
                super::replay_error(function, "nested record destructure has no declaration")
            })?;
        if declarations.len() != pending.fields.len() {
            return Err(super::replay_error(
                function,
                "nested record destructure replay is not exact",
            ));
        }
        let by_id = pending
            .fields
            .iter()
            .map(|field| (&field.field, field))
            .collect::<BTreeMap<_, _>>();
        if by_id.len() != declarations.len() {
            return Err(super::replay_error(
                function,
                "nested record destructure replay has duplicate fields",
            ));
        }
        for (ordinal, declaration) in declarations.iter().enumerate() {
            field_work = field_work.checked_add(1).ok_or_else(|| {
                super::replay_error(function, "nested record destructure work overflow")
            })?;
            if field_work > FIELD_WORK_LIMIT {
                return Err(super::replay_error(
                    function,
                    "nested record destructure exceeds its replay field bound",
                ));
            }
            let field = by_id.get(&declaration.id).ok_or_else(|| {
                super::replay_error(function, "nested record destructure omits a field")
            })?;
            let ty = crate::hir::substitute_type(&declaration.ty, pending.record, arguments)?;
            let needs_drop = super::type_needs_drop(program, function, &ty)?;
            let mut path = pending.prefix.clone();
            path.push(declaration.id.clone());
            let mut ordinal_path = pending.ordinal_prefix.clone();
            ordinal_path.push(ordinal);
            match &field.pattern {
                ResolvedRecordMatchFieldPattern::Binding(binding) => {
                    let ownership = if needs_drop {
                        match mode {
                            ResolvedMatchMode::Own => OwnershipMode::Own,
                            ResolvedMatchMode::Borrow => OwnershipMode::Borrow,
                            ResolvedMatchMode::Value => OwnershipMode::Value,
                        }
                    } else {
                        OwnershipMode::Value
                    };
                    if binding.ty != ty || binding.ownership != ownership {
                        return Err(super::replay_error(
                            function,
                            "nested record destructure replay binding is not canonical",
                        ));
                    }
                    let subtree = needs_drop
                        && mode == ResolvedMatchMode::Own
                        && crate::hir::owned_record_subtree::admitted(
                            program.declarations(),
                            instance,
                            &ty,
                        );
                    nested |= subtree;
                    non_byte_owned_terminal |= needs_drop
                        && !subtree
                        && !matches!(ty, ResolvedType::Bytes | ResolvedType::String)
                        && !crate::hir::owned_collection_record::vector(
                            program.declarations(),
                            &ty,
                        )
                        && crate::cleanup::sealed_outcome_lifecycle(&ty).is_none();
                    if needs_drop
                        && mode == ResolvedMatchMode::Own
                        && (bindings.len() >= OWNED_LEAF_LIMIT
                            || bindings
                                .insert(ordinal_path, (path, binding.id.clone()))
                                .is_some())
                    {
                        return Err(super::replay_error(
                            function,
                            "nested record destructure replay leaf inventory is invalid",
                        ));
                    }
                }
                ResolvedRecordMatchFieldPattern::Wildcard => {
                    if needs_drop && mode == ResolvedMatchMode::Own {
                        return Err(super::replay_error(
                            function,
                            "nested owned record destructure replay drops a live field",
                        ));
                    }
                }
                ResolvedRecordMatchFieldPattern::Record {
                    record,
                    instance,
                    fields,
                } => {
                    nested = true;
                    if instance != &ty {
                        return Err(super::replay_error(
                            function,
                            "nested record destructure replay instance is inconsistent",
                        ));
                    }
                    queue.push_back(Pending {
                        record,
                        instance,
                        fields,
                        prefix: path,
                        ordinal_prefix: ordinal_path,
                        depth: pending.depth + 1,
                    });
                }
            }
        }
    }
    if nested && non_byte_owned_terminal {
        return Err(super::replay_error(
            function,
            "exact nested record destructure replay did not reach owned Bytes leaves",
        ));
    }
    Ok(ExpectedDestructure {
        nested,
        bindings: bindings
            .into_iter()
            .map(|(_, (path, binding))| ExpectedBinding { path, binding })
            .collect(),
    })
}

#[cfg(test)]
mod funded;
