//! Canonical cleanup liveness shapes for direct and aggregate storage.

use super::*;
use crate::hir::CompilerDeclaration;

impl PlanBuilder<'_> {
    /// Each compiler-owned carrier occupies one flag, regardless of its payload.
    fn leaf_lifecycle(&self, ty: &ResolvedType) -> Option<CompilerDeclaration> {
        if let Some(id) = crate::cleanup::primitive_leaf_lifecycle_identity(ty) {
            return Some(id);
        }
        let declarations = &self.program.declarations;
        if crate::cleanup::is_owned_bounded_vec_type(ty)
            || crate::hir::owned_leaf_collection::is_copy_or_leaf_vec(declarations, ty)
            || crate::hir::owned_record_collection::is_owned_record_vec_type(declarations, ty)
        {
            Some(CompilerDeclaration::VecDrop)
        } else if crate::iterator_ops::is_iter(ty) {
            Some(CompilerDeclaration::IterDrop)
        } else if crate::cleanup::is_owned_bounded_box_type(ty) {
            Some(CompilerDeclaration::BoxDrop)
        } else {
            None
        }
    }

    pub(super) fn shape_for_type(
        &mut self,
        ty: &ResolvedType,
        storage: &StorageId,
        projections: &mut Vec<DeclarationId>,
    ) -> Result<FieldLivenessShape, Diagnostic> {
        if !self.needs_drop(ty)? {
            return Ok(FieldLivenessShape::NoDrop);
        }
        if let Some(id) = self.leaf_lifecycle(ty) {
            let flag = LivenessFlagId(self.next_flag);
            self.next_flag = self
                .next_flag
                .checked_add(1)
                .ok_or_else(|| plan_error("too many cleanup liveness flags"))?;
            let lifecycle = DeclarationId::compiler(id);
            self.leaves.insert(
                flag,
                LeafMetadata {
                    place: CleanupPlace {
                        storage: storage.clone(),
                        projections: projections.clone(),
                    },
                    lifecycle: lifecycle.clone(),
                },
            );
            return Ok(FieldLivenessShape::Leaf { flag, lifecycle });
        }
        let ResolvedType::Nominal {
            declaration,
            arguments,
        } = ty
        else {
            return Err(plan_error("droppable cleanup-plan type is not nominal"));
        };
        let item = self
            .program
            .types
            .iter()
            .find(|item| item.id == *declaration)
            .ok_or_else(|| plan_error(format!("unknown cleanup type `{declaration}`")))?;
        match &item.kind {
            ResolvedTypeDeclarationKind::Resource { drop } => {
                if !arguments.is_empty() {
                    return Err(plan_error("generic cleanup-plan storage is unsupported"));
                }
                let flag = LivenessFlagId(self.next_flag);
                self.next_flag = self
                    .next_flag
                    .checked_add(1)
                    .ok_or_else(|| plan_error("too many cleanup liveness flags"))?;
                self.leaves.insert(
                    flag,
                    LeafMetadata {
                        place: CleanupPlace {
                            storage: storage.clone(),
                            projections: projections.clone(),
                        },
                        lifecycle: drop.id.clone(),
                    },
                );
                Ok(FieldLivenessShape::Leaf {
                    flag,
                    lifecycle: drop.id.clone(),
                })
            }
            ResolvedTypeDeclarationKind::Record { fields }
            | ResolvedTypeDeclarationKind::Class { fields, .. } => {
                if !arguments.is_empty()
                    && !matches!(&item.kind, ResolvedTypeDeclarationKind::Record { .. })
                {
                    return Err(plan_error("generic cleanup-plan storage is unsupported"));
                }
                let mut shapes = Vec::with_capacity(fields.len());
                for field in fields {
                    projections.push(field.id.clone());
                    let field_ty = crate::hir::substitute_type(&field.ty, declaration, arguments)?;
                    let shape = self.shape_for_type(&field_ty, storage, projections)?;
                    projections.pop();
                    shapes.push(FieldLiveness {
                        field: field.id.clone(),
                        field_index: field.index,
                        shape,
                    });
                }
                Ok(FieldLivenessShape::Record {
                    declaration: declaration.clone(),
                    fields: shapes,
                })
            }
            ResolvedTypeDeclarationKind::Variant { cases } => {
                let mut case_shapes = Vec::with_capacity(cases.len());
                for case in cases {
                    let mut fields = Vec::with_capacity(case.fields.len());
                    for field in &case.fields {
                        let field_ty =
                            crate::hir::substitute_type(&field.ty, declaration, arguments)?;
                        let shape = if crate::cleanup::variant_record_field(
                            self.program,
                            ty,
                            &case.id,
                            &field.id,
                            &field_ty,
                        ) {
                            projections.push(case.id.clone());
                            projections.push(field.id.clone());
                            let shape = self.shape_for_type(&field_ty, storage, projections)?;
                            projections.pop();
                            projections.pop();
                            shape
                        } else if self.needs_drop(&field_ty)? {
                            let leaf_lifecycle = crate::cleanup::variant_leaf_lifecycle(self.program, ty, &case.id, &field.id, &field_ty)
                                .ok_or_else(|| plan_error("droppable variant field is outside its admitted cleanup profile"))?;
                            let flag = LivenessFlagId(self.next_flag);
                            self.next_flag = self
                                .next_flag
                                .checked_add(1)
                                .ok_or_else(|| plan_error("too many cleanup liveness flags"))?;
                            let lifecycle = DeclarationId::new(leaf_lifecycle);
                            let mut leaf_projections = projections.clone();
                            leaf_projections.push(case.id.clone());
                            leaf_projections.push(field.id.clone());
                            self.leaves.insert(
                                flag,
                                LeafMetadata {
                                    place: CleanupPlace {
                                        storage: storage.clone(),
                                        projections: leaf_projections,
                                    },
                                    lifecycle: lifecycle.clone(),
                                },
                            );
                            FieldLivenessShape::Leaf { flag, lifecycle }
                        } else {
                            FieldLivenessShape::NoDrop
                        };
                        fields.push(FieldLiveness {
                            field: field.id.clone(),
                            field_index: field.index,
                            shape,
                        });
                    }
                    case_shapes.push(crate::cleanup::VariantCaseLiveness {
                        case: case.id.clone(),
                        case_index: case.index,
                        fields,
                    });
                }
                Ok(FieldLivenessShape::Variant {
                    declaration: declaration.clone(),
                    cases: case_shapes,
                })
            }
        }
    }
}
