//! Structural equality over Copy records and variants that opt in with `: Eq`.
//!
//! `==` exposes every field of a value, so a declaration has to ask for it: a
//! record that wraps a secret or an identity keeps its refusal. The HIR twin,
//! which checks the retained opt-in and the shape, is `hir::variant_equality`.

use super::TypeTable;
use crate::ast::program_source::ProgramSource;
use crate::ast::{Type, TypeDeclarationKind};
use crate::diagnostic::Diagnostic;
use crate::hir::{MAX_EQUALITY_DEPTH, MAX_EQUALITY_FIELDS};
use crate::source_verify::diagnostics::{error, is_scalar_source_type};

impl TypeTable<'_> {
    /// The named types whose values `==` and `!=` compare.
    pub(in crate::source_verify) fn admits_equality(&self, ty: &Type) -> bool {
        matches!(ty, Type::Named { .. }) && self.equality_refusal(ty).is_none()
    }

    /// Why two values of `ty` have no structural equality, or `None`.
    fn equality_refusal(&self, root: &Type) -> Option<String> {
        let mut pending = vec![(root.clone(), 0usize)];
        let mut visited = 0usize;
        while let Some((ty, depth)) = pending.pop() {
            visited += 1;
            if visited > MAX_EQUALITY_FIELDS || depth > MAX_EQUALITY_DEPTH {
                return Some("the type is too large or contains itself".to_owned());
            }
            if is_scalar_source_type(&ty) || self.payload_free_variant(&ty) {
                continue;
            }
            let Type::Named { name, arguments } = &ty else {
                return Some(format!("`{ty}` is not a Copy scalar"));
            };
            if name == "Option" && arguments.as_slice() == [Type::I64] {
                continue;
            }
            let Some(declaration) = self.declaration(name) else {
                return Some(format!("`{ty}` is not declared"));
            };
            if !declaration.derives_equality() {
                return Some(format!("`{ty}` does not declare `: Eq`"));
            }
            if !arguments.is_empty() || !declaration.type_parameters.is_empty() {
                return Some(format!("`{ty}` is generic"));
            }
            match &declaration.kind {
                TypeDeclarationKind::Record { fields } => {
                    pending.extend(fields.iter().map(|field| (field.ty.clone(), depth + 1)));
                }
                TypeDeclarationKind::Variant { cases } => pending.extend(
                    cases
                        .iter()
                        .flat_map(|case| &case.fields)
                        .map(|field| (field.ty.clone(), depth + 1)),
                ),
                TypeDeclarationKind::Resource { .. } | TypeDeclarationKind::Class { .. } => {
                    return Some(format!("`{ty}` is not a record or variant"));
                }
            }
        }
        None
    }

    /// An opt-in that no comparison could use is refused where it is written.
    pub(in crate::source_verify) fn check_derived_equality(
        &self,
        program: &dyn ProgramSource,
        diagnostics: &mut Vec<Diagnostic>,
    ) {
        for declaration in program.types() {
            if !declaration.derives_equality() {
                continue;
            }
            let reason = if declaration.type_parameters.is_empty() {
                self.equality_refusal(&Type::Named {
                    name: declaration.name.clone(),
                    arguments: Vec::new(),
                })
            } else {
                Some("the declaration is generic".to_owned())
            };
            if let Some(reason) = reason {
                diagnostics.push(
                    error(
                        program,
                        "SPX-T207",
                        format!("`{}` cannot derive `Eq`: {reason}", declaration.name),
                        declaration.name_span,
                    )
                    .with_help(
                        "`: Eq` admits Copy scalars, payload-free variants, `Option<i64>` and \
                         non-generic records and variants that derive `Eq` themselves; remove it \
                         and compare the other fields explicitly",
                    ),
                );
            }
        }
    }
}
