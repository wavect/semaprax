//! Classes: their members, the parent they name, method calls and the
//! implicit conversion of a value to an ancestor class.
use super::*;
use crate::ast::{Function, TypeDeclaration};
use hir::ResolvedExprKind as R;

type Checked<T> = Result<T, Vec<Diagnostic>>;

pub(super) fn methods(program: &Program) -> impl Iterator<Item = &Function> {
    program.types.iter().flat_map(|declaration| {
        let methods = match &declaration.kind {
            TypeDeclarationKind::Class { methods, .. } => methods.as_slice(),
            _ => &[],
        };
        methods.iter()
    })
}

/// The fields and methods of a class, each in the namespace of the class.
pub(super) fn push_members(
    declarations: &mut Vec<WorkspaceOperationDeclaration>,
    index: &mut BTreeMap<String, usize>,
    program: &Program,
    class: &TypeDeclaration,
) -> Checked<()> {
    let TypeDeclarationKind::Class { fields, methods } = &class.kind else {
        return Ok(());
    };
    for field in fields {
        push_operation_member(
            declarations,
            index,
            program,
            &field.stable_id,
            "class_field",
            class.explicit_id && field.explicit_id,
            &field.name,
            field.name_span,
            field.span,
            &class.stable_id,
        )?;
    }
    for method in methods {
        push_operation_member(
            declarations,
            index,
            program,
            &method.stable_id,
            "method",
            class.explicit_id && method.explicit_id,
            &method.name,
            method.name_span,
            method.span,
            &class.stable_id,
        )?;
    }
    Ok(())
}

/// The types in the head of a class and of its own fields. The bodies of its
/// methods are collected with the functions of the module.
#[allow(clippy::too_many_arguments)]
pub(super) fn collect_declaration(
    program: &Program,
    class: &TypeDeclaration,
    resolved: &hir::ResolvedTypeDeclaration,
    tokens: &[crate::lexer::Token],
    declaration_index: &BTreeMap<String, usize>,
    import_index: &BTreeMap<(String, ModuleUseKind, String, String), usize>,
    declarations: &mut [WorkspaceOperationDeclaration],
    imports: &mut [WorkspaceOperationImport],
) -> Checked<()> {
    let (
        TypeDeclarationKind::Class { fields, methods },
        hir::ResolvedTypeDeclarationKind::Class {
            fields: resolved_fields,
            methods: resolved_methods,
        },
    ) = (&class.kind, &resolved.kind)
    else {
        return Err(operation_sidecar_disagreement());
    };
    let same_methods = methods
        .iter()
        .map(|method| method.stable_id.as_str())
        .eq(resolved_methods.iter().map(|method| method.as_str()));
    // The checked fields start with those of the ancestors.
    let inherited = resolved_fields.len().checked_sub(fields.len());
    let Some(inherited) = inherited.filter(|_| same_methods) else {
        return Err(operation_sidecar_disagreement());
    };
    if let Some(parent) = &class.extends {
        let id = parent_id(program, parent).ok_or_else(operation_sidecar_disagreement)?;
        let parent_fields = declarations
            .iter()
            .filter(|item| {
                item.kind == "class_field" && item.namespace_owner.as_deref() == Some(id)
            })
            .map(|item| item.id.as_str())
            .collect::<Vec<_>>();
        let first = inherited
            .checked_sub(parent_fields.len())
            .ok_or_else(operation_sidecar_disagreement)?;
        let checked = resolved_fields.iter().skip(first);
        if !checked
            .take(parent_fields.len())
            .map(|field| field.id.as_str())
            .eq(parent_fields)
        {
            return Err(operation_sidecar_disagreement());
        }
        let Type::Named { name, .. } = parent else {
            return Err(operation_sidecar_disagreement());
        };
        let head = tokens
            .iter()
            .find(|token| {
                token.span.start >= class.name_span.end
                    && token.kind == crate::lexer::TokenKind::LBrace
            })
            .ok_or_else(operation_sidecar_disagreement)?;
        let span = find_identifier_token(tokens, name, class.name_span.end, head.span.start)?;
        push_bound_operation_occurrence(
            program,
            id,
            ModuleUseKind::Type,
            span,
            Some(&class.stable_id),
            declaration_index,
            import_index,
            declarations,
            imports,
        )?;
    } else if inherited != 0 {
        return Err(operation_sidecar_disagreement());
    }
    for (field, resolved_field) in fields.iter().zip(resolved_fields.iter().skip(inherited)) {
        if field.stable_id != resolved_field.id.as_str() || field.name != resolved_field.name {
            return Err(operation_sidecar_disagreement());
        }
        let mut cursor = field.name_span.end;
        collect_operation_type_occurrences(
            program,
            &field.ty,
            &resolved_field.ty,
            tokens,
            &mut cursor,
            field.span.end,
            Some(&class.stable_id),
            declaration_index,
            import_index,
            declarations,
            imports,
        )?;
    }
    Ok(())
}

/// The class that a head names: one of this module or an import. A parent
/// with type arguments has none.
fn parent_id<'a>(program: &'a Program, parent: &Type) -> Option<&'a str> {
    let Type::Named { name, arguments } = parent else {
        return None;
    };
    if !arguments.is_empty() {
        return None;
    }
    let local = program
        .types
        .iter()
        .filter(|item| item.name == *name)
        .map(|item| item.stable_id.as_str());
    let imported = program
        .module_uses
        .iter()
        .filter(|item| item.kind == ModuleUseKind::Type && item.alias == *name)
        .map(|item| item.persistent_id.as_str());
    let mut found = local.chain(imported);
    let id = found.next()?;
    found.next().is_none().then_some(id)
}

/// A method call, or a value that becomes a value of an ancestor class. The
/// conversion has no text. Each other pair is `None`.
#[allow(clippy::too_many_arguments)]
pub(super) fn collect(
    program: &Program,
    source: &Expr,
    resolved: &hir::ResolvedExpr,
    tokens: &[crate::lexer::Token],
    owner: &str,
    declaration_index: &BTreeMap<String, usize>,
    import_index: &BTreeMap<(String, ModuleUseKind, String, String), usize>,
    declarations: &mut [WorkspaceOperationDeclaration],
    imports: &mut [WorkspaceOperationImport],
) -> Option<Checked<()>> {
    let (method_span, receiver, args, callee, resolved_args) = match (&source.kind, &resolved.kind)
    {
        (_, R::Upcast { source: inner }) => {
            return Some(collect_operation_expr_occurrences(
                program,
                source,
                inner,
                tokens,
                owner,
                declaration_index,
                import_index,
                declarations,
                imports,
            ));
        }
        (
            ExprKind::MethodCall {
                receiver,
                method_span,
                type_arguments,
                args,
                ..
            },
            R::Call {
                callee,
                args: resolved_args,
                ..
            },
        ) if type_arguments.is_empty() => {
            (method_span, Some(&**receiver), args, callee, resolved_args)
        }
        (
            ExprKind::SuperMethod {
                method_span, args, ..
            },
            R::Call {
                callee,
                args: resolved_args,
                ..
            },
        ) => (method_span, None, args, callee, resolved_args),
        _ => return None,
    };
    let Some((resolved_receiver, resolved_args)) = resolved_args
        .split_first()
        .filter(|(_, rest)| rest.len() == args.len())
    else {
        return Some(Err(operation_sidecar_disagreement()));
    };
    let is_method = declaration_index
        .get(callee.as_str())
        .is_some_and(|position| declarations[*position].kind == "method");
    // The receiver of `super` is the parameter `self`, without a text.
    let is_self = |receiver: &hir::ResolvedExpr| {
        let place = match &receiver.kind {
            R::Upcast { source } => &source.kind,
            other => other,
        };
        matches!(place, R::Place(place) if place.projections.is_empty())
    };
    if !is_method || receiver.is_none() && !is_self(resolved_receiver) {
        return Some(Err(operation_sidecar_disagreement()));
    }
    if let Err(error) = push_member_operation_occurrence(
        program,
        callee.as_str(),
        *method_span,
        tokens,
        owner,
        None,
        declaration_index,
        declarations,
    ) {
        return Some(Err(error));
    }
    let receiver = receiver.map(|receiver| (receiver, resolved_receiver));
    Some(
        receiver
            .into_iter()
            .chain(args.iter().zip(resolved_args))
            .try_for_each(|(argument, resolved_argument)| {
                collect_operation_expr_occurrences(
                    program,
                    argument,
                    resolved_argument,
                    tokens,
                    owner,
                    declaration_index,
                    import_index,
                    declarations,
                    imports,
                )
            }),
    )
}
