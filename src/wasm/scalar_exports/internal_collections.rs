//! Internal collection and text bodies retain the public scalar-only ABI.
use super::*;
use crate::string_ops::StringOp;

/// What a body may own beside its scalars. No owner crosses a signature in
/// either profile.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Profile {
    /// The program uses a map or a set.
    Collections,
    /// The function builds a local `string`, without views, maps or calls that
    /// transport text.
    Text,
}

impl Profile {
    fn admits(
        self,
        program: &ResolvedProgram,
        ty: &ResolvedType,
        ownership: OwnershipMode,
    ) -> bool {
        if self == Self::Text {
            return if *ty == ResolvedType::String {
                matches!(ownership, OwnershipMode::Own | OwnershipMode::Borrow)
            } else {
                ownership == OwnershipMode::Value && internal_value_type(ty)
            };
        }
        if hir::is_scalar_resolved_type(ty)
            || crate::variant_guards::copy_variant(&program.declarations, ty)
        {
            ownership == OwnershipMode::Value
        } else if *ty == ResolvedType::String || crate::map_ops::is_collection(ty) {
            matches!(ownership, OwnershipMode::Own | OwnershipMode::Borrow)
        } else {
            *ty == ResolvedType::Str && ownership == OwnershipMode::Borrow
        }
    }

    /// The text profile takes the closed first three waves and the operations
    /// that touch no text. Views, files and the text toolkit stay outside.
    fn admits_string_op(self, operation: StringOp) -> bool {
        self == Self::Collections
            || StringOp::ALL.contains(&operation)
            || !operation.touches_string()
    }

    fn refuse(
        self,
        program: &ResolvedProgram,
        expression: &ResolvedExpr,
        function: &DeclarationId,
    ) -> Diagnostic {
        let (beside, help) = match self {
            Self::Collections => (
                "a map",
                "beside a map, a body behind `--export` uses scalars, texts and variants of \
                 scalars; build a program that does more from `main`, without `--export`",
            ),
            Self::Text => (
                "a local text",
                "beside a local text, a body behind `--export` uses scalars, `Option` and \
                 `Result` of scalars, `while`, and text operations such as `string_concat`, \
                 `string_len` and `string_from_char`; use `--profile text-toolkit-v1` for more \
                 text operations, or build the whole program from `main` without `--export`",
            ),
        };
        admission(format!(
            "function `{function}` contains {}, which a web export with {beside} does not take",
            words::form(program, expression)
        ))
        .with_help(help)
        .placed(expression.span)
    }
}

/// Whether `function` binds an owned `string` in its body. A text that is only
/// an operand, as in `"a" == "b"`, does not select the text profile.
pub(super) fn binds_text(function: &ResolvedFunction) -> bool {
    let mut pending = vec![&function.body];
    while let Some(expression) = pending.pop() {
        if let ResolvedExprKind::Block { statements, .. } = &expression.kind {
            if statements.iter().any(|statement| {
                matches!(statement, ResolvedStatement::Let { binding, .. }
                    if binding.ty == ResolvedType::String
                        && binding.ownership == OwnershipMode::Own)
            }) {
                return true;
            }
        }
        hir::push_resolved_expression_children_in_authored_order(expression, &mut pending);
    }
    false
}

pub(super) fn validate_expression(
    program: &ResolvedProgram,
    expression: &ResolvedExpr,
    function: &DeclarationId,
    profile: Profile,
) -> Result<(), Diagnostic> {
    let refuse = |expression: &ResolvedExpr| profile.refuse(program, expression, function);
    // HIR is independently validated before this profile check. Owning locals
    // settle through that exact replayed CleanupPlan; no owner crosses a wrapper.
    let mut pending = vec![expression];
    let mut nodes = 0usize;
    while let Some(expression) = pending.pop() {
        nodes += 1;
        if nodes > 65_536 {
            return Err(capacity(
                "Public Scalar Export Profile v1 collection body exceeds 65536 expression nodes",
            ));
        }
        if !profile.admits(program, &expression.ty, expression.ownership) {
            return Err(refuse(expression));
        }
        match &expression.kind {
            ResolvedExprKind::VecConstructor { .. } => return Err(refuse(expression)),
            // Texts compare for equality only: ordering needs another runtime
            // import, which the text profile does not select.
            ResolvedExprKind::Binary { op, left, .. }
                if profile == Profile::Text
                    && left.ty == ResolvedType::String
                    && !matches!(op, crate::ast::BinaryOp::Eq | crate::ast::BinaryOp::Ne) =>
            {
                return Err(refuse(expression));
            }
            ResolvedExprKind::Int(_)
            | ResolvedExprKind::Int32(_)
            | ResolvedExprKind::Char(_)
            | ResolvedExprKind::Uint8(_)
            | ResolvedExprKind::Uint32(_)
            | ResolvedExprKind::Usize(_)
            | ResolvedExprKind::Float32(_)
            | ResolvedExprKind::Float64(_)
            | ResolvedExprKind::Bool(_)
            | ResolvedExprKind::String(_)
            | ResolvedExprKind::BorrowedUtf8Literal(_)
            | ResolvedExprKind::Unary { .. }
            | ResolvedExprKind::Binary { .. }
            | ResolvedExprKind::If { .. } => {}
            ResolvedExprKind::Place(place) if place.projections.is_empty() => {}
            ResolvedExprKind::BorrowPlace { operation, .. }
                if operation.as_str() == crate::byte_ops::STRING_AS_STR_ID => {}
            ResolvedExprKind::Call {
                instance,
                callee,
                type_arguments,
                args,
            } => {
                if instance.is_some() {
                    return Err(refuse(expression));
                }
                let signature = if let Some(operation) = crate::map_ops::by_id(callee.as_str()) {
                    operation.type_signature(type_arguments)
                } else if !type_arguments.is_empty() {
                    None
                } else if let Some(operation) = crate::string_ops::by_id(callee.as_str()) {
                    profile
                        .admits_string_op(operation)
                        .then(|| (operation.param_types().to_vec(), operation.return_type()))
                } else if let Some(operation) = crate::str_ops::by_id(callee.as_str()) {
                    Some((operation.param_types().to_vec(), operation.return_type()))
                } else {
                    program.resolve_call_target(callee, None).map(|target| {
                        (
                            target.params.iter().map(|param| param.ty.clone()).collect(),
                            target.return_type.clone(),
                        )
                    })
                };
                let Some((params, result)) = signature else {
                    return Err(refuse(expression));
                };
                if expression.ty != result
                    || params.len() != args.len()
                    || params.iter().zip(args).any(|(ty, arg)| ty != &arg.ty)
                {
                    return Err(refuse(expression));
                }
            }
            ResolvedExprKind::Block { statements, .. } => {
                for statement in statements {
                    match statement {
                        ResolvedStatement::Let { binding, .. }
                        | ResolvedStatement::Assign {
                            binding,
                            field: None,
                            ..
                        } if profile.admits(program, &binding.ty, binding.ownership) => {}
                        ResolvedStatement::While { .. }
                        | ResolvedStatement::LexicalWhile { .. } => {}
                        _ => return Err(refuse(expression)),
                    }
                }
            }
            ResolvedExprKind::ConstructVariant { .. }
                if crate::variant_guards::copy_variant(&program.declarations, &expression.ty) => {}
            ResolvedExprKind::Match {
                mode: hir::ResolvedMatchMode::Value,
                scrutinee,
                ..
            } if crate::loop_calls::resolved_match_scrutinee_admitted(
                &program.declarations,
                &scrutinee.ty,
            ) => {}
            _ => return Err(refuse(expression)),
        }
        hir::push_resolved_expression_children_in_authored_order(expression, &mut pending);
    }
    Ok(())
}
