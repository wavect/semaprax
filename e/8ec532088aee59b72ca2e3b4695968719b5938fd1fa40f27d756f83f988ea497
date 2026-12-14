//! Borrowed Record-Field Uniqueness v1 descriptors. The operation reuses the
//! explicit sort-key layout derivation only; it never selects the consuming
//! sort opcode, renews an owner, or treats a reserved prefix as authority.
use super::sort_keys::{self, FieldWire};
use crate::hir::{
    DeclarationId, DeclarationIndex, OwnershipMode, ResolvedExpr, ResolvedExprKind, ResolvedType,
};
pub(crate) const NAME: &str = "vec_unique_by";
pub(crate) const PREFIX: &str = "core.vec.unique-by.v1:";
pub(crate) const MAX_FIELD_BYTES: usize = 256;
#[cfg(test)]
use sort_keys::MAX_DESCRIPTOR_BYTES;
pub(crate) const SHAPE: &str = "vec_unique_by requires an explicit monomorphic Copy or owned-leaf record, one literal String or non-floating Copy scalar field, and an available named Vec owner or borrow";

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Descriptor {
    pub(crate) element: String,
    pub(crate) layout: String,
    pub(crate) field: DeclarationId,
}

/// The closed v1 key profile: exact-byte String plus integer-like Copy scalars.
/// Floating fields stay refused, so no numeric-equality contract is implied.
pub(crate) fn resolved_key(ty: &ResolvedType) -> bool {
    matches!(
        ty,
        ResolvedType::String
            | ResolvedType::I64
            | ResolvedType::I32
            | ResolvedType::U8
            | ResolvedType::Usize
            | ResolvedType::Bool
            | ResolvedType::Char
    )
}
pub(crate) fn source_key(ty: &crate::ast::Type) -> bool {
    use crate::ast::Type;
    matches!(
        ty,
        Type::String | Type::I64 | Type::I32 | Type::U8 | Type::Usize | Type::Bool | Type::Char
    )
}

/// One ordinary ASCII identifier; the literal never becomes a runtime String.
pub(crate) fn literal(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_FIELD_BYTES
        && !value.as_bytes()[0].is_ascii_digit()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
fn ascending(value: &str) -> Option<String> {
    if !literal(value) {
        return None;
    }
    // Bounded by MAX_FIELD_BYTES; a refused budget yields "" and fails closed.
    let selector = crate::bounded_output::budgeted_format(format_args!("{value}:asc"));
    (!selector.is_empty()).then_some(selector)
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

/// Resolved derivation from current declarations; the complete layout comes
/// from the explicit-sort derivation of the same one-field ascending selector.
pub(crate) fn resolve(
    index: &DeclarationIndex,
    element: &ResolvedType,
    value: &str,
) -> Option<Descriptor> {
    // The legacy two-Bytes carrier binds its host layout lazily; a borrowed
    // read may not bind, so that family stays outside v1.
    if crate::hir::owned_record_collection::is_admitted_owned_record_collection_element(
        index, element,
    ) {
        return None;
    }
    let selected = sort_keys::resolve(index, element, &ascending(value)?)?;
    let (element_key, layout, selected_field) = selected.into_ascending_field()?;
    let ResolvedType::Nominal { declaration, .. } = element else {
        return None;
    };
    let field = index
        .record_fields(declaration)?
        .iter()
        .find(|field| field.id == selected_field)?;
    if !resolved_key(&field.ty) || index.declaration(&field.id)?.name != value {
        return None;
    }
    let descriptor = Descriptor {
        element: element_key,
        layout,
        field: selected_field,
    };
    descriptor.reserve_identity()?;
    Some(descriptor)
}

/// Independent source derivation; no resolved or generated facts enter.
pub(crate) fn source(declaration: &crate::ast::TypeDeclaration, value: &str) -> Option<Descriptor> {
    let selected = sort_keys::source(declaration, &ascending(value)?)?;
    let (element_key, layout, selected_field) = selected.into_ascending_field()?;
    let crate::ast::TypeDeclarationKind::Record { fields } = &declaration.kind else {
        return None;
    };
    // Independent spelling of the legacy two-Bytes family closed above.
    if fields.len() == 3
        && fields
            .iter()
            .filter(|field| field.ty == crate::ast::Type::Bytes)
            .count()
            == 2
    {
        return None;
    }
    let field = fields
        .iter()
        .find(|field| field.stable_id == selected_field.as_str())?;
    if field.name != value || !source_key(&field.ty) {
        return None;
    }
    let descriptor = Descriptor {
        element: element_key,
        layout,
        field: selected_field,
    };
    descriptor.reserve_identity()?;
    Some(descriptor)
}

/// Complete current replay: the stored descriptor must equal a fresh
/// derivation of its own field name over the current declarations.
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

/// The one runtime child: an available named Vec owner or borrow, no path.
pub(crate) fn arguments(args: &[ResolvedExpr], element: &ResolvedType) -> bool {
    matches!(args, [source]
        if super::resolved_vec_matches(&source.ty, element)
        && matches!(source.ownership, OwnershipMode::Own | OwnershipMode::Borrow)
        && matches!(&source.kind, ResolvedExprKind::Place(place) if place.projections.is_empty()))
}

pub(crate) struct Use<'a> {
    pub(crate) element: &'a ResolvedType,
    pub(crate) source: &'a ResolvedExpr,
    pub(crate) identity: &'a str,
}

/// Exact HIR shape only; callers that read storage must also `replay`.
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
    if !callee.as_str().starts_with(PREFIX)
        || !arguments(args, element)
        || expression.ty != ResolvedType::Bool
        || expression.ownership != OwnershipMode::Value
    {
        return None;
    }
    Some(Use {
        element,
        source: &args[0],
        identity: callee.as_str(),
    })
}

/// Loan receiver: the whole named Vec root is borrowed for the call interval.
pub(crate) fn borrowed_source(call: &ResolvedExpr, position: usize) -> bool {
    position == 0 && inspect(call).is_some()
}

/// Any requested descriptor-prefixed call; selection never proves validity.
pub(crate) fn uses(program: &crate::hir::ResolvedProgram) -> bool {
    program
        .functions
        .iter()
        .chain(
            program
                .function_instances
                .iter()
                .map(|instance| &instance.function),
        )
        .any(|function| {
            function
                .requires
                .iter()
                .chain(std::iter::once(&function.body))
                .chain(function.ensures.iter())
                .any(|root| {
                    let mut found = false;
                    crate::hir::visit_resolved_calls(root, &mut |callee, _, _| {
                        found |= callee.as_str().starts_with(PREFIX)
                    });
                    found
                })
        })
}

/// Source-level selection for the additive prelude contract.
pub(crate) fn source_uses(program: &dyn crate::ast::program_source::ProgramSource) -> bool {
    let uses = |function: &crate::ast::Function| {
        function
            .requires
            .iter()
            .chain(std::iter::once(&function.body))
            .chain(&function.ensures)
            .any(|root| {
                let mut found = false;
                // Reuse the exhaustive AST visitor and its existing overflow
                // route. Within its fixed-depth contour the query has no heap
                // frontier; this is presence only, never admission authority.
                root.visit_calls(&mut |name, _| found |= name == NAME);
                found
            })
    };
    program.functions().profile_iter().any(uses)
        || program.types().iter().any(|ty| {
            matches!(&ty.kind, crate::ast::TypeDeclarationKind::Class { methods, .. }
                if methods.iter().any(uses))
        })
}

/// Literal call routing shared by the iterative and reference resolvers.
pub(crate) fn literal_call(name: &str) -> bool {
    name == NAME || name == sort_keys::NAME
}

/// Test-only coherent descriptor substitution. The scratch-failure status
/// source binds the full descriptor callee, so a swapped callee is refused
/// against its stale lowered plan (`SPX-H006` status-source sequence) and is
/// independently valid HIR only after every derived ownership proof is rebuilt.
#[cfg(test)]
pub(crate) fn rederive_substituted(program: &mut crate::hir::ResolvedProgram, function: &str) {
    let stale = crate::hir::validate(program).unwrap_err();
    assert_eq!(stale.code, "SPX-H006");
    assert!(
        stale
            .message
            .contains("non-canonical status-source sequence"),
        "{stale:?}"
    );
    let index = program
        .functions
        .iter()
        .position(|candidate| candidate.id.as_str() == function)
        .unwrap();
    program.functions[index].loan_plan =
        crate::loan_plan::build_plan(&*program, &program.functions[index]).unwrap();
    program.functions[index].cleanup =
        crate::cleanup::build_inventory(&*program, &program.functions[index]).unwrap();
    program.functions[index].cleanup_plan =
        crate::cleanup_plan::build_plan(&*program, &program.functions[index]).unwrap();
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod source_probe_tests;
