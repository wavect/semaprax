//! Equality over payload-free variants and structural Copy types.
//!
//! `a == b` and `a != b` are admitted over one non-generic variant whose
//! every case carries no payload. Such a value is Copy and its whole meaning
//! is the selected case, so equality compares the case tag. They are also
//! admitted over `Option<i64>` and over non-generic records and variants of
//! Copy fields whose declaration derives `Eq`: fields compare in declaration
//! order, and a variant compares its case before the payload of that case.
//!
//! The HIR keeps the ordinary `Binary` node. The declaration index and each
//! resolved type keep the `: Eq` opt-in. This module requires both to agree and
//! checks the opt-in and the shape of every nominal comparison without trusting
//! source verification; each backend checks both again before it reads a field.

use super::expr_nodes::{ResolvedExpr, ResolvedExprKind};
use super::ids::DeclarationId;
use super::nodes::{DeclarationKind, ResolvedProgram, ResolvedType};
use super::{hir_error, DeclarationIndex};
use crate::ast::BinaryOp;
use crate::diagnostic::Diagnostic;

/// Nesting of fields below a compared value.
pub(crate) const MAX_EQUALITY_DEPTH: usize = 32;
/// Fields that one comparison reaches, each occurrence counted.
pub(crate) const MAX_EQUALITY_FIELDS: usize = 4_096;

impl ResolvedProgram {
    /// Whether `ty` is a non-generic variant whose every case is payload-free:
    /// `==` and `!=` admit it without an opt-in.
    pub fn is_payload_free_variant(&self, ty: &ResolvedType) -> bool {
        payload_free_variant(&self.declarations, ty).is_some()
    }

    /// Whether the aggregate `ty` admits `==`: a payload-free variant,
    /// `Option<i64>`, or a record or variant that derives `Eq` and holds Copy
    /// scalars and such aggregates only.
    pub(crate) fn is_structural_copy(&self, ty: &ResolvedType) -> bool {
        matches!(ty, ResolvedType::Nominal { .. }) && structural_copy(&self.declarations, ty)
    }
}

impl DeclarationIndex {
    /// Whether the record or variant `declaration` opts in with `: Eq`.
    pub fn derives_equality(&self, declaration: &DeclarationId) -> bool {
        self.derived_equality.contains(declaration)
    }
}

/// The index and the resolved types name the same `: Eq` declarations, each a
/// record or variant.
pub(super) fn validate_opt_ins(program: &ResolvedProgram) -> Result<(), Diagnostic> {
    let index = &program.declarations;
    let mut derived = 0usize;
    for item in &program.types {
        if item.derives_equality != index.derives_equality(&item.id) {
            return Err(hir_error(format!(
                "derived equality of type `{}` disagrees with its declaration index",
                item.id
            )));
        }
        if item.derives_equality {
            derived += 1;
            let kind = index.declaration(&item.id).map(|found| found.kind);
            if !matches!(
                kind,
                Some(DeclarationKind::Record | DeclarationKind::Variant)
            ) {
                return Err(hir_error(format!(
                    "type `{}` cannot derive equality",
                    item.id
                )));
            }
        }
    }
    if derived != index.derived_equality.len() {
        return Err(hir_error(
            "declaration index derives equality for an unresolved type",
        ));
    }
    Ok(())
}

/// Refuse `==` and `!=` over a nominal type that has no structural equality.
/// Every other operand type keeps the rule of its own validator.
pub(super) fn validate_operands(
    declarations: &DeclarationIndex,
    expression: &ResolvedExpr,
) -> Result<(), Diagnostic> {
    let ResolvedExprKind::Binary { op, left, .. } = &expression.kind else {
        return Ok(());
    };
    if matches!(op, BinaryOp::Eq | BinaryOp::Ne)
        && matches!(left.ty, ResolvedType::Nominal { .. })
        && !structural_copy(declarations, &left.ty)
    {
        return Err(hir_error(format!(
            "equality on type `{}` requires a declaration that derives `Eq`",
            left.ty.identity_key()
        )));
    }
    Ok(())
}

fn structural_copy(declarations: &DeclarationIndex, root: &ResolvedType) -> bool {
    let mut pending = vec![(root, 0usize)];
    let mut visited = 0usize;
    while let Some((ty, depth)) = pending.pop() {
        visited += 1;
        if visited > MAX_EQUALITY_FIELDS || depth > MAX_EQUALITY_DEPTH {
            return false;
        }
        if super::is_scalar_resolved_type(ty) || payload_free_variant(declarations, ty).is_some() {
            continue;
        }
        let ResolvedType::Nominal {
            declaration,
            arguments,
        } = ty
        else {
            return false;
        };
        if declaration.as_str() == crate::prelude::OPTION_ID
            && arguments.as_slice() == [ResolvedType::I64]
        {
            continue;
        }
        if !arguments.is_empty()
            || !declarations.derives_equality(declaration)
            || declarations
                .type_parameters(declaration)
                .is_some_and(|parameters| !parameters.is_empty())
        {
            return false;
        }
        match declarations.declaration(declaration).map(|item| item.kind) {
            Some(DeclarationKind::Record) => {
                let Some(fields) = declarations.record_fields(declaration) else {
                    return false;
                };
                pending.extend(fields.iter().map(|field| (&field.ty, depth + 1)));
            }
            Some(DeclarationKind::Variant) => {
                let Some(cases) = declarations.variant_cases(declaration) else {
                    return false;
                };
                let fields = cases.iter().flat_map(|case| case.fields.iter());
                pending.extend(fields.map(|field| (&field.ty, depth + 1)));
            }
            _ => return false,
        }
    }
    true
}

pub(crate) fn payload_free_variant<'a>(
    declarations: &DeclarationIndex,
    ty: &'a ResolvedType,
) -> Option<&'a DeclarationId> {
    let ResolvedType::Nominal {
        declaration,
        arguments,
    } = ty
    else {
        return None;
    };
    if declarations.declaration(declaration)?.kind != DeclarationKind::Variant
        || !arguments.is_empty()
        || declarations
            .type_parameters(declaration)
            .is_some_and(|parameters| !parameters.is_empty())
    {
        return None;
    }
    let cases = declarations.variant_cases(declaration)?;
    (!cases.is_empty() && cases.iter().all(|case| case.fields.is_empty())).then_some(declaration)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derived_equality_survives_the_cache_wire_and_covers_nested_fields() {
        let source = r#"module equality.wire;
@id("wire.inner") record Inner : Eq { @id("wire.inner.x") x: i64, }
@id("wire.outer") record Outer : Eq { @id("wire.outer.inner") inner: Inner, }
@id("app.main") fn main() -> i64 {
    let a = Outer { inner: Inner { x: 1 } };
    if a == a { 1 } else { 0 }
}
"#;
        let ast = crate::check(source, "equality-wire.spx").unwrap();
        let program = crate::hir::resolve(&ast).unwrap();
        let wire = crate::cache_codec::encode(&program).unwrap();
        let mut restored: ResolvedProgram = crate::cache_codec::decode(&wire).unwrap();
        assert_eq!(restored.types, program.types);
        assert_eq!(restored.declarations.derived_equality.len(), 2);
        assert_eq!(crate::cache_codec::encode(&restored).unwrap(), wire);
        crate::hir::validate(&restored).unwrap();

        // The outer record keeps its opt-in, but the field it reaches has none.
        let inner = DeclarationId::new("wire.inner");
        assert!(restored.declarations.derived_equality.remove(&inner));
        let error = crate::hir::validate(&restored).unwrap_err();
        assert!(error.message.contains("disagrees"), "{error:?}");
        let item = restored.types.iter_mut().find(|item| item.id == inner);
        item.unwrap().derives_equality = false;
        let error = crate::hir::validate(&restored).unwrap_err();
        assert_eq!(error.code, "SPX-H006");
        assert!(error.message.contains("derives `Eq`"), "{error:?}");
    }
}
