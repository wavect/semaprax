//! Checked scalar slot updates. Descriptors authenticate the complete current
//! nominal layout; a reserved prefix alone never grants storage authority.
use super::sort_keys::{self, FieldWire};
use crate::hir::{
    DeclarationId, DeclarationIndex, OwnershipMode, ResolvedExpr, ResolvedExprKind, ResolvedType,
};
pub(crate) const NAME: &str = "vec_update_field";
pub(crate) const PREFIX: &str = "core.vec.update-field.v1:";
pub(crate) const SHAPE: &str = "vec_update_field requires an invariant-free explicit monomorphic flat owned-leaf record, a usize index, an exact Copy scalar value, and a literal scalar field name as its last argument";
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Descriptor {
    pub(crate) element: String,
    pub(crate) layout: String,
    pub(crate) field: DeclarationId,
}
impl Descriptor {
    fn wire(&self) -> FieldWire<'_> {
        FieldWire {
            element: &self.element,
            layout: &self.layout,
            field: self.field.as_str(),
        }
    }

    pub(super) fn reserve_identity(&self) -> Option<usize> {
        self.wire().reserve(PREFIX)
    }

    pub(crate) fn identity(&self) -> Option<String> {
        self.wire().encode(PREFIX)
    }
}

#[cfg(test)]
pub(crate) fn decode(identity: &str) -> Option<Descriptor> {
    let wire = FieldWire::decode(PREFIX, identity)?;
    Some(Descriptor {
        element: wire.element.to_owned(),
        layout: wire.layout.to_owned(),
        field: DeclarationId::new(wire.field),
    })
}

pub(crate) fn resolve(
    index: &DeclarationIndex,
    element: &ResolvedType,
    name: &str,
) -> Option<Descriptor> {
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = element
    else {
        return None;
    };
    if !arguments.is_empty()
        || index.has_record_invariant(declaration)
        || !super::field_unique::literal(name)
    {
        return None;
    }
    let fields = crate::hir::owned_leaf_collection::layout(index, element)?.fields?;
    let field = fields
        .iter()
        .find(|f| index.declaration(&f.id).is_some_and(|d| d.name == name))?;
    if !super::resolved_element_is_admitted(&field.ty) {
        return None;
    }
    let selected = sort_keys::resolve(
        index,
        element,
        &crate::bounded_output::budgeted_format(format_args!("{name}:asc")),
    )?;
    let (element, layout, field) = selected.into_ascending_field()?;
    let result = Descriptor {
        element,
        layout,
        field,
    };
    result.reserve_identity()?;
    Some(result)
}
/// Source-owned independent derivation; never accepts resolved layout facts.
#[cfg(test)]
pub(crate) fn source(declaration: &crate::ast::TypeDeclaration, name: &str) -> Option<Descriptor> {
    if !declaration.invariants().is_empty()
        || !crate::source_verify::owned_leaf_declaration_admitted(declaration, &|_| false)
        || !super::field_unique::literal(name)
    {
        return None;
    }
    let crate::ast::TypeDeclarationKind::Record { fields } = &declaration.kind else {
        return None;
    };
    let field = fields.iter().find(|f| f.name == name)?;
    if !super::ast_element_is_admitted(&field.ty) {
        return None;
    }
    let selected = sort_keys::source(
        declaration,
        &crate::bounded_output::budgeted_format(format_args!("{name}:asc")),
    )?;
    let (element, layout, field) = selected.into_ascending_field()?;
    let result = Descriptor {
        element,
        layout,
        field,
    };
    result.reserve_identity()?;
    Some(result)
}
fn with_source<T>(
    declaration: &crate::ast::TypeDeclaration,
    name: &str,
    finish: impl FnOnce(FieldWire<'_>) -> Option<T>,
) -> Option<T> {
    if !declaration.invariants().is_empty()
        || !crate::source_verify::owned_leaf_declaration_admitted(declaration, &|_| false)
        || !super::field_unique::literal(name)
    {
        return None;
    }
    let crate::ast::TypeDeclarationKind::Record { fields } = &declaration.kind else {
        return None;
    };
    let field = fields.iter().find(|f| f.name == name)?;
    if !super::ast_element_is_admitted(&field.ty) {
        return None;
    }
    sort_keys::with_source_field(
        declaration,
        crate::bounded_output::budgeted_format(format_args!("{name}:asc")),
        |wire| {
            wire.reserve(PREFIX)?;
            finish(wire)
        },
    )
}

/// Validation discards the descriptor before any output reservation.
pub(crate) fn validate_source(declaration: &crate::ast::TypeDeclaration, name: &str) -> Option<()> {
    with_source(declaration, name, |_| Some(()))
}

pub(crate) fn source_identity(
    declaration: &crate::ast::TypeDeclaration,
    name: &str,
) -> Option<String> {
    with_source(declaration, name, |wire| wire.encode(PREFIX))
}

pub(crate) fn replay(
    index: &DeclarationIndex,
    element: &ResolvedType,
    identity: &str,
) -> Option<Descriptor> {
    let (mut verified, _, _) = checked_field(index, element, identity)?;
    // The old decoded strings retained just the wire bytes. Discard the
    // derivation's spare formatting capacity before returning its owners.
    verified.element.shrink_to_fit();
    verified.layout.shrink_to_fit();
    Some(verified)
}

fn checked_field<'a>(
    index: &'a DeclarationIndex,
    element: &ResolvedType,
    identity: &str,
) -> Option<(Descriptor, usize, &'a ResolvedType)> {
    let wire = FieldWire::decode(PREFIX, identity)?;
    let (position, name, ty) = wire.lookup(index, element)?;
    let verified = resolve(index, element, name)?;
    (verified.wire() == wire).then_some((verified, position, ty))
}

/// Declaration-order position and type of the replayed field.
pub(crate) fn position(
    index: &DeclarationIndex,
    element: &ResolvedType,
    identity: &str,
) -> Option<(usize, ResolvedType)> {
    let (_, position, ty) = checked_field(index, element, identity)?;
    Some((position, ty.clone()))
}

pub(crate) fn arguments(
    args: &[ResolvedExpr],
    element: &ResolvedType,
    field: &ResolvedType,
) -> bool {
    matches!(args, [source,index,value] if super::resolved_vec_matches(&source.ty,element) && source.ownership == OwnershipMode::Own && index.ty == ResolvedType::Usize && index.ownership == OwnershipMode::Value && value.ty == *field && value.ownership == OwnershipMode::Value && super::resolved_element_is_admitted(field))
}
pub(crate) struct Use<'a> {
    pub(crate) element: &'a ResolvedType,
    pub(crate) source: &'a ResolvedExpr,
    pub(crate) index: &'a ResolvedExpr,
    pub(crate) value: &'a ResolvedExpr,
    pub(crate) identity: &'a str,
}
pub(crate) fn inspect(expression: &ResolvedExpr) -> Option<Use<'_>> {
    let ResolvedExprKind::Call {
        callee,
        type_arguments,
        instance: None,
        args,
    } = &expression.kind
    else {
        return None;
    };
    let [element] = type_arguments.as_slice() else {
        return None;
    };
    let [source, index, value] = args.as_slice() else {
        return None;
    };
    if !callee.as_str().starts_with(PREFIX)
        || !arguments(args, element, &value.ty)
        || expression.ownership != OwnershipMode::Own
        || !super::resolved_vec_matches(&expression.ty, element)
    {
        return None;
    }
    Some(Use {
        element,
        source,
        index,
        value,
        identity: callee.as_str(),
    })
}
pub(crate) fn uses(program: &crate::hir::ResolvedProgram) -> bool {
    super::uses_descriptor(program, PREFIX)
}
pub(crate) fn source_uses(program: &dyn crate::ast::program_source::ProgramSource) -> bool {
    super::source_calls(program, NAME)
}

/// Complete ordinary-call signature, including the descriptor's exact RHS type.
pub(crate) fn params(
    index: &DeclarationIndex,
    element: &ResolvedType,
    identity: &str,
) -> Option<Vec<crate::hir::ResolvedParam>> {
    let (_, field) = position(index, element, identity)?;
    let mut params = super::resolved_params_in(index, super::VecOp::UpdateField, element);
    params[2].ty = field;
    Some(params)
}

#[cfg(test)]
mod tests;
