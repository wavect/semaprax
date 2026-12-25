//! Recursive Variants v1 (`docs/RECURSIVE-VARIANTS-V1.md`).
//!
//! A case field that names a variant on a cycle of case fields is a *node*
//! field: it refers to an immutable node instead of holding the value. The
//! resolver wraps its initializer in one `core.list.node` call, which copies
//! the value into the node store of the running program. No source names that
//! call. A recursive variant is Copy, and no value of it needs a cleanup: the
//! store is released with the call that the host started.
//!
//! A `string` field of such a variant is a *text* field: the parser reads it as
//! `str`, a view of a text that the same store owns. The resolver wraps its
//! initializer in one `core.list.text` call, which copies the bytes, unless the
//! initializer is a text that an arm of a `match` took from another node; the
//! two nodes then share it. No other declared field is a `str`.
use crate::ast::program_source::ProgramSource;
use crate::ast::{Type, TypeDeclaration, TypeDeclarationKind};
use crate::hir::{
    CompilerDeclaration, DeclarationId, DeclarationIndex, DeclarationKind, ExpressionId,
    IdentityOrigin, OwnershipMode, ResolvedExpr, ResolvedExprKind, ResolvedProgram, ResolvedType,
    ValueId,
};
use std::collections::BTreeSet;

/// Nodes, and texts copied for them, that one call of the host may make.
pub(crate) const MAX_NODES: u32 = 1_048_576;
/// UTF-8 bytes that the texts of these nodes may hold together.
pub(crate) const MAX_TEXT_BYTES: u32 = 67_108_864;
/// Over [`MAX_NODES`] or [`MAX_TEXT_BYTES`], or without memory for a node or a
/// text, in the status domain `list_ops::STATUS_DOMAIN`.
pub(crate) const LIMIT_CODE: u32 = 4;

/// A field that refers to a node or a text has the facts of a Copy scalar. This also ends
/// every walk over the types of a recursive variant.
const HANDLE: &ResolvedType = &ResolvedType::Usize;

fn plain_variant<'a>(index: &DeclarationIndex, ty: &'a ResolvedType) -> Option<&'a DeclarationId> {
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    else {
        return None;
    };
    (arguments.is_empty()
        && index.declaration(declaration).is_some_and(|item| {
            item.kind == DeclarationKind::Variant
                && item.identity_origin != IdentityOrigin::CompilerOwned
        })
        && index
            .type_parameters(declaration)
            .is_some_and(|parameters| parameters.is_empty()))
    .then_some(declaration)
}

fn targets<'a>(
    index: &'a DeclarationIndex,
    owner: &DeclarationId,
    pending: &mut Vec<&'a DeclarationId>,
) {
    let cases = index.variant_cases(owner).unwrap_or_default();
    for field in cases.iter().flat_map(|case| &case.fields) {
        pending.extend(plain_variant(index, &field.ty));
    }
}

/// A variant without type parameters that its own case fields reach again.
pub(crate) fn is_recursive(index: &DeclarationIndex, ty: &ResolvedType) -> bool {
    let Some(root) = plain_variant(index, ty) else {
        return false;
    };
    let mut pending = Vec::new();
    targets(index, root, &mut pending);
    let mut seen = BTreeSet::new();
    while let Some(target) = pending.pop() {
        if target == root {
            return true;
        }
        if seen.insert(target) {
            targets(index, target, &mut pending);
        }
    }
    false
}

/// A recursive variant that owns nothing beside its nodes: the only one that a
/// case field may name.
pub(crate) fn is_node(index: &DeclarationIndex, ty: &ResolvedType) -> bool {
    is_recursive(index, ty)
        && index
            .type_flags(ty)
            .is_some_and(|flags| flags.copy && flags.sized && !flags.needs_drop)
}

/// Every recursive variant that the node fields of `root` reach, `root` first.
pub(crate) fn reachable(index: &DeclarationIndex, root: &ResolvedType) -> Vec<ResolvedType> {
    let mut found = vec![root.clone()];
    let mut next = 0;
    while let Some(ResolvedType::Nominal { declaration, .. }) = found.get(next).cloned() {
        let cases = index.variant_cases(&declaration).unwrap_or_default();
        for field in cases.iter().flat_map(|case| &case.fields) {
            if is_recursive(index, &field.ty) && !found.contains(&field.ty) {
                found.push(field.ty.clone());
            }
        }
        next += 1;
    }
    found
}

/// A case field that refers to a node or to a text of the node store.
pub(crate) fn refers(index: &DeclarationIndex, field: &ResolvedType) -> bool {
    *field == ResolvedType::Str || is_recursive(index, field)
}

/// The type whose facts a case field adds to its variant.
pub(crate) fn fact_type<'a>(index: &DeclarationIndex, field: &'a ResolvedType) -> &'a ResolvedType {
    if refers(index, field) {
        HANDLE
    } else {
        field
    }
}

/// The call that makes the node of one field from its value.
pub(crate) fn node_call(id: ExpressionId, ty: &ResolvedType, value: ResolvedExpr) -> ResolvedExpr {
    ResolvedExpr {
        id,
        ty: ty.clone(),
        ownership: OwnershipMode::Value,
        span: value.span,
        kind: ResolvedExprKind::Call {
            callee: DeclarationId::compiler(CompilerDeclaration::ListOperation(
                crate::list_ops::ListOp::Node,
            )),
            type_arguments: vec![ty.clone()],
            instance: None,
            args: vec![value],
        },
    }
}

/// The value of a node field, when this expression is the call that makes it.
pub(crate) fn node_value(expression: &ResolvedExpr) -> Option<&ResolvedExpr> {
    match &expression.kind {
        ResolvedExprKind::Call {
            callee,
            instance: None,
            type_arguments,
            args,
        } if callee.as_str() == crate::list_ops::NODE_ID
            && matches!(type_arguments.as_slice(), [ty] if *ty == expression.ty) =>
        {
            match args.as_slice() {
                [value] => Some(value),
                _ => None,
            }
        }
        _ => None,
    }
}

/// The call that makes the text of one field from its `string`, which it reads.
pub(crate) fn text_call(id: ExpressionId, value: ResolvedExpr) -> ResolvedExpr {
    ResolvedExpr {
        id,
        ty: ResolvedType::Str,
        ownership: OwnershipMode::Borrow,
        span: value.span,
        kind: ResolvedExprKind::Call {
            callee: DeclarationId::compiler(CompilerDeclaration::ListOperation(
                crate::list_ops::ListOp::Text,
            )),
            type_arguments: Vec::new(),
            instance: None,
            args: vec![value],
        },
    }
}

/// The value of a field that refers to a node or a text, from the value that the
/// source gives it. A `str` stays as it is: the field shares that text.
pub(crate) fn field_call(id: ExpressionId, ty: &ResolvedType, value: ResolvedExpr) -> ResolvedExpr {
    match (ty, &value.ty) {
        (ResolvedType::Str, ResolvedType::Str) => value,
        (ResolvedType::Str, _) => text_call(id, value),
        _ => node_call(id, ty, value),
    }
}

/// The `string` of a text field, when this expression is the call that copies it.
pub(crate) fn text_value(expression: &ResolvedExpr) -> Option<&ResolvedExpr> {
    match &expression.kind {
        ResolvedExprKind::Call {
            callee,
            instance: None,
            type_arguments,
            args,
        } if callee.as_str() == crate::list_ops::TEXT_ID
            && type_arguments.is_empty()
            && expression.ty == ResolvedType::Str =>
        {
            match args.as_slice() {
                [value] if value.ty == ResolvedType::String => Some(value),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Whether `id` is a name that an arm of a `match` binds to a payload field.
/// The validator authenticates each of these ids at its arm, and a payload is a
/// `str` only in a node, so a `str` under such a name is a text of the store.
pub(crate) fn arm_binding(id: &ValueId) -> bool {
    let mut path = id.as_str().rsplit('.');
    let number =
        |part: Option<&str>| part.is_some_and(|part| part.bytes().all(|b| b.is_ascii_digit()));
    number(path.next())
        && path.next() == Some("binding")
        && number(path.next())
        && path.next() == Some("arm")
}

/// Whether this expression is a text of another node, which a new node shares.
pub(crate) fn shared_text(expression: &ResolvedExpr) -> bool {
    expression.ty == ResolvedType::Str
        && expression.ownership == OwnershipMode::Borrow
        && matches!(&expression.kind, ResolvedExprKind::Place(place)
            if place.projections.is_empty() && arm_binding(&place.root))
}

/// The initializer as the source wrote it.
pub(crate) fn authored(expression: &ResolvedExpr) -> &ResolvedExpr {
    node_value(expression)
        .or_else(|| text_value(expression))
        .unwrap_or(expression)
}

/// A node field holds exactly one node call, a text field one text call or a
/// shared text, and no other field holds such a call.
pub(crate) fn initializer_agrees(
    index: &DeclarationIndex,
    field: &ResolvedType,
    value: &ResolvedExpr,
) -> bool {
    if *field == ResolvedType::Str {
        return text_value(value).is_some() || shared_text(value);
    }
    text_value(value).is_none() && is_recursive(index, field) == node_value(value).is_some()
}

/// Whether the program makes a node, so that an engine carries the store.
pub(crate) fn program_uses(program: &ResolvedProgram) -> bool {
    crate::program_scope::fact(program, crate::program_scope::Fact::Nodes, || {
        program
            .types
            .iter()
            .any(|item| is_recursive(&program.declarations, &nominal(&item.id)))
    })
}

/// Whether a recursive variant of the program has a text field.
pub(crate) fn program_holds_texts(program: &ResolvedProgram) -> bool {
    let index = &program.declarations;
    program_uses(program)
        && program.types.iter().any(|item| {
            let cases = index.variant_cases(&item.id).unwrap_or_default();
            cases
                .iter()
                .flat_map(|case| &case.fields)
                .any(|field| field.ty == ResolvedType::Str)
        })
}

fn nominal(declaration: &DeclarationId) -> ResolvedType {
    ResolvedType::Nominal {
        declaration: declaration.clone(),
        arguments: Vec::new(),
    }
}

/// The source twin of [`is_recursive`].
pub(crate) fn ast_is_recursive<'a>(
    lookup: impl Fn(&str) -> Option<&'a TypeDeclaration>,
    ty: &Type,
) -> bool {
    fn plain<'a>(
        lookup: &impl Fn(&str) -> Option<&'a TypeDeclaration>,
        ty: &Type,
    ) -> Option<&'a TypeDeclaration> {
        let Type::Named { name, arguments } = ty else {
            return None;
        };
        lookup(name).filter(|item| {
            arguments.is_empty()
                && item.type_parameters.is_empty()
                && matches!(item.kind, TypeDeclarationKind::Variant { .. })
        })
    }
    fn targets<'a>(
        lookup: &impl Fn(&str) -> Option<&'a TypeDeclaration>,
        item: &'a TypeDeclaration,
        pending: &mut Vec<&'a TypeDeclaration>,
    ) {
        if let TypeDeclarationKind::Variant { cases } = &item.kind {
            pending.extend(
                cases
                    .iter()
                    .flat_map(|case| &case.fields)
                    .filter_map(|field| plain(lookup, &field.ty)),
            );
        }
    }
    let Some(root) = plain(&lookup, ty) else {
        return false;
    };
    let mut pending = Vec::new();
    targets(&lookup, root, &mut pending);
    let mut seen = BTreeSet::new();
    while let Some(target) = pending.pop() {
        if target.name == root.name {
            return true;
        }
        if seen.insert(target.name.as_str()) {
            targets(&lookup, target, &mut pending);
        }
    }
    false
}

/// The source twin of [`refers`].
pub(crate) fn ast_program_refers(program: &dyn ProgramSource, ty: &Type) -> bool {
    *ty == Type::Str || ast_program_is_recursive(program, ty)
}

/// Whether the first case of this variant names no type and holds no text. An importing module
/// builds the values of a private stub from first cases, so a recursive variant
/// crosses a module boundary only when that construction ends.
pub(crate) fn ast_ends_first(declaration: &TypeDeclaration) -> bool {
    matches!(&declaration.kind, TypeDeclarationKind::Variant { cases }
    if cases.first().is_some_and(|case| {
        case.fields.iter().all(|field| !matches!(field.ty, Type::Named { .. } | Type::Str))
    }))
}

/// [`ast_is_recursive`] by the declarations of one program.
pub(crate) fn ast_program_is_recursive(program: &dyn ProgramSource, ty: &Type) -> bool {
    let types = program.types();
    matches!(ty, Type::Named { .. })
        && ast_is_recursive(|name| types.iter().find(|item| item.name == name), ty)
}
