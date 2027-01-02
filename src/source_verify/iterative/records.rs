//! Record, variant, and record-update construction frames: per-field
//! preparation and resumption.

use crate::ast::{
    Expr, ExprKind, FieldDeclaration, FieldInitializer, ParamMode, Type, TypeDeclaration,
    TypeDeclarationKind, VariantCaseDeclaration,
};
use crate::diagnostic::Diagnostic;
use crate::source_verify::binding::{Availability, Binding, CheckedValue};
use crate::source_verify::diagnostics::{error, reject_native_unit_value};
use crate::source_verify::hints;
use crate::source_verify::loans::mark_value_sources_moved;
use crate::source_verify::place::{overlapping_place_state, source_place};
use crate::source_verify::scope::VerifierFrame;
use crate::source_verify::type_table::{effective_record_fields, TypeTable};
use crate::source_verify::IterativeVerifier;
use std::collections::HashSet;

#[cfg(test)]
mod records_before_extended;

/// Only the immediate update operand may omit a whole-place read. The
/// resume frame still checks loans and consumes the root before field zero.
pub(super) fn read_state(
    frame: Option<&VerifierFrame<'_>>,
    expression: &Expr,
    binding: &Binding,
    types: &TypeTable<'_>,
    allow_moves: bool,
) -> Availability {
    let state = overlapping_place_state(binding, &[]);
    if state == Availability::Moved
        && allow_moves
        && repairs_base(frame, expression, binding, types)
    {
        Availability::Available
    } else {
        state
    }
}

fn repairs_base(
    frame: Option<&VerifierFrame<'_>>,
    expression: &Expr,
    binding: &Binding,
    types: &TypeTable<'_>,
) -> bool {
    let Some(VerifierFrame::ResumeUpdateBase { base, fields, .. }) = frame else {
        return false;
    };
    std::ptr::eq(*base, expression) && replaces_every_move(fields, binding, types)
}

/// Whether `fields` replaces every moved path of a repairable root. A flat
/// record may be a concrete generic instance; a nested tree may not hold one.
fn replaces_every_move(
    fields: &[FieldInitializer],
    binding: &Binding,
    types: &TypeTable<'_>,
) -> bool {
    if binding.mode != ParamMode::Own
        || binding.moved_places.is_empty()
        || !(types.is_flat_owned_byte_record(&binding.ty)
            || (types.is_nested_owned_byte_record(&binding.ty)
                && records_are_monomorphic(types, &binding.ty)))
    {
        return false;
    }
    // A join keeps every path that moved on only some edges as `MaybeMoved`,
    // even when its ancestors are definitely partial, so one uncertain path
    // refuses the repair.
    let mut supplied = HashSet::new();
    fields
        .iter()
        .all(|field| supplied.insert(field.name.as_str()))
        && binding.moved_places.iter().all(|(path, state)| {
            *state == Availability::Moved
                && path
                    .first()
                    .is_some_and(|name| supplied.contains(name.as_str()))
                && names_owned_bytes(types, &binding.ty, path)
        })
}

/// Whether `path` selects one `Bytes` leaf or one whole owned byte record,
/// after substituting the arguments of each record on the way.
fn names_owned_bytes(types: &TypeTable<'_>, root: &Type, path: &[String]) -> bool {
    let mut ty = root.clone();
    for name in path {
        let Some(field) = types
            .record_fields(&ty)
            .and_then(|fields| fields.iter().find(|field| field.name == *name))
            .and_then(|field| types.record_field_type(&ty, field))
        else {
            return false;
        };
        ty = field;
    }
    !path.is_empty() && (ty == Type::Bytes || types.is_nested_owned_byte_record(&ty))
}

/// Call only for an admitted root, whose record tree is acyclic and bounded.
/// Generic records stay outside nested repair even as intact siblings.
pub(super) fn records_are_monomorphic(types: &TypeTable<'_>, root: &Type) -> bool {
    let mut pending = vec![root];
    while let Some(ty) = pending.pop() {
        let Type::Named { name, arguments } = ty else {
            continue;
        };
        let Some(declaration) = types.declaration(name) else {
            return false;
        };
        let TypeDeclarationKind::Record { fields } = &declaration.kind else {
            return false;
        };
        if !arguments.is_empty() {
            return false;
        }
        pending.extend(fields.iter().map(|field| &field.ty));
    }
    true
}

impl<'a, 'v, 'p> IterativeVerifier<'a, 'v, 'p> {
    /// A template body is checked as a specialization without type parameters,
    /// so `read_state` sees `Pair<Bytes, T>` as a concrete instance. Look up
    /// the authored function and refuse the repair that it let through.
    fn refuse_template_repair(&mut self, base: &Expr, fields: &[FieldInitializer], scope: usize) {
        let ExprKind::Var(name) = &base.kind else {
            return;
        };
        let in_template = self
            .functions
            .get(self.current.name())
            .is_some_and(|function| !function.payload().type_parameters.is_empty());
        if !in_template || !self.allow_moves {
            return;
        }
        let Some(binding) = self.scopes[scope].bindings.get(name) else {
            return;
        };
        if binding.availability == Availability::Available
            && matches!(&binding.ty, Type::Named { arguments, .. } if !arguments.is_empty())
            && replaces_every_move(fields, binding, self.types)
        {
            self.diagnostics.push(
                error(
                    self.program,
                    "SPX-O109",
                    format!("use of partially moved place `{name}`"),
                    base.span,
                )
                .with_help("replace a moved field in a function without type parameters"),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn frame_prepare_record_field(
        &mut self,
        expression: &'p Expr,
        type_name: &'p str,
        type_arguments: &'p [Type],
        fields: &'p [crate::ast::FieldInitializer],
        declared_fields: Option<&'p [FieldDeclaration]>,
        scope: usize,
        index: usize,
        mut supplied: HashSet<&'p str>,
    ) -> Result<(), Diagnostic> {
        #[cfg(test)]
        if self.operators_before_799 || self.extended_before_799 {
            return self.before_extended_frame_prepare_record_field(
                expression,
                type_name,
                type_arguments,
                fields,
                declared_fields,
                scope,
                index,
                supplied,
            );
        }
        #[cfg(test)]
        if self.recovery_legacy {
            return self.recovery_old_frame_prepare_record_field(
                expression,
                type_name,
                type_arguments,
                fields,
                declared_fields,
                scope,
                index,
                supplied,
            );
        }
        let field = &fields[index];
        let declared = self
            .types
            .declared_field(type_name, &field.name)
            .or_else(|| {
                declared_fields.and_then(|declared| {
                    declared
                        .iter()
                        .find(|candidate| candidate.name == field.name)
                })
            });
        let duplicate = !supplied.insert(field.name.as_str());
        if duplicate || (declared.is_none() && declared_fields.is_some()) {
            self.diagnostics
                .push(crate::source_verify::hints::members::field(
                    error(
                        self.program,
                        "SPX-T212",
                        format!(
                            "unknown or duplicate field `{}` in `{type_name}` construction",
                            field.name
                        ),
                        field.span,
                    ),
                    &field.name,
                    declared_fields,
                    fields.iter().map(|item| item.name.as_str()),
                ));
        }
        self.frames.push(VerifierFrame::ResumeRecordField {
            expression,
            type_name,
            type_arguments,
            fields,
            declared_fields,
            scope,
            index,
            supplied,
        });
        self.frames.push(VerifierFrame::Enter {
            expression: &field.value,
            scope,
        });
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn frame_resume_record_field(
        &mut self,
        expression: &'p Expr,
        type_name: &'p str,
        type_arguments: &'p [Type],
        fields: &'p [crate::ast::FieldInitializer],
        declared_fields: Option<&'p [FieldDeclaration]>,
        scope: usize,
        index: usize,
        supplied: HashSet<&'p str>,
    ) -> Result<(), Diagnostic> {
        #[cfg(test)]
        if self.operators_before_799 || self.extended_before_799 {
            return self.before_extended_frame_resume_record_field(
                expression,
                type_name,
                type_arguments,
                fields,
                declared_fields,
                scope,
                index,
                supplied,
            );
        }
        let actual = self.values.pop().unwrap_or(None);
        let field = &fields[index];
        let declared = self
            .types
            .declared_field(type_name, &field.name)
            .or_else(|| {
                declared_fields.and_then(|declared| {
                    declared
                        .iter()
                        .find(|candidate| candidate.name == field.name)
                })
            });
        if let (Some(declared), Some(actual)) = (declared, actual) {
            reject_native_unit_value(self.program, &field.value, &actual, self.diagnostics);
            let expected = self
                .types
                .declaration(type_name)
                .and_then(|declaration| {
                    TypeTable::substitute_variant_type(declaration, type_arguments, &declared.ty)
                })
                .unwrap_or_else(|| declared.ty.clone());
            let refused_field = self
                .recovery
                .declared_field_refusal(
                    type_name,
                    declared,
                    self.program,
                    self.types,
                    self.diagnostics,
                )
                .is_some();
            if !refused_field
                && actual.ty != expected
                && !self.recovery.explains(&field.value, &expected)
            {
                self.diagnostics.push(hints::with_optional_help(
                    error(
                        self.program,
                        "SPX-T215",
                        format!(
                            "field `{}.{}` expects {}, received {}",
                            type_name, field.name, expected, actual.ty
                        ),
                        field.value.span,
                    ),
                    hints::text_values::copy_help(&expected, &actual.ty, &field.value),
                ));
            }
            if self.types.needs_drop(&expected) && actual.mode == ParamMode::Own {
                if self.allow_moves {
                    mark_value_sources_moved(
                        self.program,
                        &field.value,
                        &mut self.scopes[scope].bindings,
                        self.types,
                        self.diagnostics,
                    );
                } else {
                    self.diagnostics.push(error(
                        self.program,
                        "SPX-O105",
                        "contract expression cannot transfer an owned record field",
                        field.value.span,
                    ));
                }
            } else if self.types.needs_drop(&expected)
                && actual.ty == expected
                && matches!(actual.mode, ParamMode::Borrow | ParamMode::Shared)
            {
                self.diagnostics.push(error(
                    self.program,
                    "SPX-O108",
                    "cannot move an owned field through a borrowed or shared record",
                    field.value.span,
                ));
            }
        }
        let next = index + 1;
        if fields.get(next).is_some() {
            self.frames.push(VerifierFrame::PrepareRecordField {
                expression,
                type_name,
                type_arguments,
                fields,
                declared_fields,
                scope,
                index: next,
                supplied,
            });
        } else {
            if let Some(declared_fields) = declared_fields {
                for field in declared_fields {
                    if !supplied.contains(field.name.as_str()) {
                        self.diagnostics.push(error(
                            self.program,
                            "SPX-T213",
                            format!(
                                "record `{type_name}` construction is missing field `{}`",
                                field.name
                            ),
                            expression.span,
                        ));
                    }
                }
                let instance = Type::Named {
                    name: type_name.to_owned(),
                    arguments: type_arguments.to_vec(),
                };
                crate::source_verify::declared_type::string_record::reject(
                    self.program,
                    &instance,
                    "constructed",
                    expression.span,
                    self.types,
                    self.diagnostics,
                );
                self.values.push(Some(CheckedValue::returned(
                    instance.clone(),
                    self.types.needs_drop(&instance),
                )));
            } else {
                self.values.push(None);
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn frame_prepare_variant_field(
        &mut self,
        expression: &'p Expr,
        type_name: &'p str,
        type_arguments: &'p [Type],
        case_name: &'p str,
        fields: &'p [crate::ast::FieldInitializer],
        declaration: Option<&'p TypeDeclaration>,
        case: Option<&'p VariantCaseDeclaration>,
        scope: usize,
        index: usize,
        mut supplied: HashSet<&'p str>,
    ) -> Result<(), Diagnostic> {
        #[cfg(test)]
        if self.operators_before_799 || self.extended_before_799 {
            return self.before_extended_frame_prepare_variant_field(
                expression,
                type_name,
                type_arguments,
                case_name,
                fields,
                declaration,
                case,
                scope,
                index,
                supplied,
            );
        }
        let field = &fields[index];
        let declared = case.and_then(|case| {
            case.fields
                .iter()
                .find(|candidate| candidate.name == field.name)
        });
        if !supplied.insert(field.name.as_str()) || (case.is_some() && declared.is_none()) {
            self.diagnostics.push(crate::source_verify::hints::members::field(error(self.program, "SPX-T212", format!("unknown or duplicate payload field `{}` in `{type_name}::{case_name}` construction", field.name), field.span), &field.name, case.map(|case| case.fields.as_slice()), fields.iter().map(|item| item.name.as_str())));
        }
        self.frames.push(VerifierFrame::ResumeVariantField {
            expression,
            type_name,
            type_arguments,
            case_name,
            fields,
            declaration,
            case,
            scope,
            index,
            supplied,
        });
        self.frames.push(VerifierFrame::Enter {
            expression: &field.value,
            scope,
        });
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn frame_resume_variant_field(
        &mut self,
        expression: &'p Expr,
        type_name: &'p str,
        type_arguments: &'p [Type],
        case_name: &'p str,
        fields: &'p [crate::ast::FieldInitializer],
        declaration: Option<&'p TypeDeclaration>,
        case: Option<&'p VariantCaseDeclaration>,
        scope: usize,
        index: usize,
        supplied: HashSet<&'p str>,
    ) -> Result<(), Diagnostic> {
        #[cfg(test)]
        if self.operators_before_799 || self.extended_before_799 {
            return self.before_extended_frame_resume_variant_field(
                expression,
                type_name,
                type_arguments,
                case_name,
                fields,
                declaration,
                case,
                scope,
                index,
                supplied,
            );
        }
        let actual = self.values.pop().unwrap_or(None);
        let field = &fields[index];
        let declared = case.and_then(|case| {
            case.fields
                .iter()
                .find(|candidate| candidate.name == field.name)
        });
        if let (Some(declaration), Some(declared), Some(actual)) = (declaration, declared, actual) {
            reject_native_unit_value(self.program, &field.value, &actual, self.diagnostics);
            let expected =
                TypeTable::substitute_variant_type(declaration, type_arguments, &declared.ty)
                    .unwrap_or_else(|| declared.ty.clone());
            let refused_field = self
                .recovery
                .declared_field_refusal(
                    type_name,
                    declared,
                    self.program,
                    self.types,
                    self.diagnostics,
                )
                .is_some();
            let agrees = if self.types.holds_node_text(declaration, &expected) {
                hints::text_values::fills_node_text(
                    &actual.ty,
                    &field.value,
                    &self.scopes[scope].bindings,
                )
            } else {
                actual.ty == expected
            };
            if !refused_field && !agrees && !self.recovery.explains(&field.value, &expected) {
                let expected =
                    hints::text_values::written_field(self.types, declaration, &expected);
                self.diagnostics.push(hints::with_optional_help(
                    error(
                        self.program,
                        "SPX-T215",
                        format!(
                            "payload `{}::{}.{}` expects {}, received {}",
                            type_name, case_name, field.name, expected, actual.ty
                        ),
                        field.value.span,
                    ),
                    hints::text_values::copy_help(&expected, &actual.ty, &field.value),
                ));
            }
            if self.types.needs_drop(&expected) && actual.mode == ParamMode::Own {
                if self.allow_moves {
                    mark_value_sources_moved(
                        self.program,
                        &field.value,
                        &mut self.scopes[scope].bindings,
                        self.types,
                        self.diagnostics,
                    );
                } else {
                    self.diagnostics.push(error(
                        self.program,
                        "SPX-O105",
                        "contract expression cannot transfer an owned variant payload",
                        field.value.span,
                    ));
                }
            } else if self.types.needs_drop(&expected)
                && actual.ty == expected
                && matches!(actual.mode, ParamMode::Borrow | ParamMode::Shared)
            {
                self.diagnostics.push(error(
                    self.program,
                    "SPX-O108",
                    "cannot move an owned variant payload through a borrowed or shared value",
                    field.value.span,
                ));
            }
        }
        let next = index + 1;
        if fields.get(next).is_some() {
            self.frames.push(VerifierFrame::PrepareVariantField {
                expression,
                type_name,
                type_arguments,
                case_name,
                fields,
                declaration,
                case,
                scope,
                index: next,
                supplied,
            });
        } else {
            if let Some(case) = case {
                for field in &case.fields {
                    if !supplied.contains(field.name.as_str()) {
                        self.diagnostics.push(error(self.program, "SPX-T213", format!("variant construction `{type_name}::{case_name}` is missing payload field `{}`", field.name), expression.span));
                    }
                }
                let instance = Type::Named {
                    name: type_name.to_owned(),
                    arguments: type_arguments.to_vec(),
                };
                self.values.push(Some(CheckedValue::returned(
                    instance.clone(),
                    self.types.needs_drop(&instance),
                )));
            } else if declaration.is_some() {
                let instance = Type::Named {
                    name: type_name.to_owned(),
                    arguments: type_arguments.to_vec(),
                };
                self.values.push(Some(CheckedValue::returned(
                    instance.clone(),
                    self.types.needs_drop(&instance),
                )));
            } else {
                self.values.push(None);
            }
        }
        Ok(())
    }

    pub(super) fn frame_resume_update_base(
        &mut self,
        expression: &'p Expr,
        base: &'p Expr,
        fields: &'p [crate::ast::FieldInitializer],
        scope: usize,
    ) -> Result<(), Diagnostic> {
        #[cfg(test)]
        if self.operators_before_799 || self.extended_before_799 {
            return self.before_extended_frame_resume_update_base(expression, base, fields, scope);
        }
        let Some(base_value) = self.values.pop().flatten() else {
            self.values.push(None);
            return Ok(());
        };
        reject_native_unit_value(self.program, base, &base_value, self.diagnostics);
        if self.loop_depth != 0
            && crate::source_verify::diagnostics::reject_loop_record_update(
                self.program,
                self.types,
                expression,
                &base_value,
                self.diagnostics,
            )
            .is_none()
        {
            self.values.push(None);
            return Ok(());
        }
        if crate::source_verify::declared_type::collection_record::admitted(
            &base_value.ty,
            self.types,
        ) {
            self.diagnostics.push(error(
                self.program,
                "SPX-T268",
                "Vec-bearing record update is outside the nested collection-record profile",
                expression.span,
            ));
            self.values.push(None);
            return Ok(());
        }
        let Some(declared_fields) = effective_record_fields(self.types, &base_value.ty) else {
            self.diagnostics.push(error(
                self.program,
                "SPX-T215",
                format!(
                    "record update requires a record base, received {}",
                    base_value.ty
                ),
                base.span,
            ));
            self.values.push(None);
            return Ok(());
        };
        let nested_update = (self.types.is_nested_owned_byte_record(&base_value.ty)
            && !self.types.is_flat_owned_byte_record(&base_value.ty))
            || crate::source_verify::declared_type::string_record::admitted(
                &base_value.ty,
                self.types,
            );
        if nested_update
            && source_place(base, &self.scopes[scope].bindings, self.types)
                .is_none_or(|place| !place.projections.is_empty())
        {
            self.diagnostics.push(error(
                self.program,
                "SPX-O117",
                "nested owned-record update requires an exact named owned base place",
                expression.span,
            ));
        }
        // Check before the base is consumed and its moved paths are forgotten.
        self.refuse_template_repair(base, fields, scope);
        if self.types.needs_drop(&base_value.ty) {
            match base_value.mode {
                ParamMode::Own if self.allow_moves => mark_value_sources_moved(
                    self.program,
                    base,
                    &mut self.scopes[scope].bindings,
                    self.types,
                    self.diagnostics,
                ),
                ParamMode::Own => self.diagnostics.push(error(
                    self.program,
                    "SPX-O105",
                    "contract expression cannot transfer an owned record update base",
                    base.span,
                )),
                ParamMode::Borrow | ParamMode::Shared => self.diagnostics.push(error(
                    self.program,
                    "SPX-O108",
                    "cannot update an owned record through a borrowed or shared base",
                    base.span,
                )),
                ParamMode::Value => {}
            }
        }
        if !fields.is_empty() {
            self.frames.push(VerifierFrame::PrepareUpdateField {
                expression,
                base_type: base_value.ty,
                fields,
                declared_fields,
                scope,
                index: 0,
                supplied: HashSet::new(),
            });
        } else {
            self.values.push(Some(CheckedValue::returned(
                base_value.ty.clone(),
                self.types.needs_drop(&base_value.ty),
            )));
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn frame_prepare_update_field(
        &mut self,
        expression: &'p Expr,
        base_type: Type,
        fields: &'p [crate::ast::FieldInitializer],
        declared_fields: &'p [FieldDeclaration],
        scope: usize,
        index: usize,
        mut supplied: HashSet<&'p str>,
    ) -> Result<(), Diagnostic> {
        #[cfg(test)]
        if self.operators_before_799 || self.extended_before_799 {
            return self.before_extended_frame_prepare_update_field(
                expression,
                base_type,
                fields,
                declared_fields,
                scope,
                index,
                supplied,
            );
        }
        let field = &fields[index];
        let declared = declared_fields
            .iter()
            .find(|candidate| candidate.name == field.name);
        if !supplied.insert(field.name.as_str()) || declared.is_none() {
            self.diagnostics
                .push(crate::source_verify::hints::members::field(
                    error(
                        self.program,
                        "SPX-T212",
                        format!(
                            "unknown or duplicate field `{}` in `{}` update",
                            field.name, base_type
                        ),
                        field.span,
                    ),
                    &field.name,
                    Some(declared_fields),
                    fields.iter().map(|item| item.name.as_str()),
                ));
        }
        self.frames.push(VerifierFrame::ResumeUpdateField {
            expression,
            base_type,
            fields,
            declared_fields,
            scope,
            index,
            supplied,
        });
        self.frames.push(VerifierFrame::Enter {
            expression: &field.value,
            scope,
        });
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn frame_resume_update_field(
        &mut self,
        expression: &'p Expr,
        base_type: Type,
        fields: &'p [crate::ast::FieldInitializer],
        declared_fields: &'p [FieldDeclaration],
        scope: usize,
        index: usize,
        supplied: HashSet<&'p str>,
    ) -> Result<(), Diagnostic> {
        #[cfg(test)]
        if self.operators_before_799 || self.extended_before_799 {
            return self.before_extended_frame_resume_update_field(
                expression,
                base_type,
                fields,
                declared_fields,
                scope,
                index,
                supplied,
            );
        }
        let actual = self.values.pop().unwrap_or(None);
        let field = &fields[index];
        let declared = declared_fields
            .iter()
            .find(|candidate| candidate.name == field.name);
        if let (Some(declared), Some(actual)) = (declared, actual) {
            reject_native_unit_value(self.program, &field.value, &actual, self.diagnostics);
            let expected = self
                .types
                .record_field_type(&base_type, declared)
                .unwrap_or_else(|| declared.ty.clone());
            let refused_field = match &base_type {
                Type::Named { name, .. } => self
                    .recovery
                    .declared_field_refusal(
                        name,
                        declared,
                        self.program,
                        self.types,
                        self.diagnostics,
                    )
                    .is_some(),
                _ => false,
            };
            if !refused_field
                && actual.ty != expected
                && !self.recovery.explains(&field.value, &expected)
            {
                self.diagnostics.push(hints::with_optional_help(
                    error(
                        self.program,
                        "SPX-T215",
                        format!(
                            "field `{}.{}` expects {}, received {}",
                            base_type, field.name, expected, actual.ty
                        ),
                        field.value.span,
                    ),
                    hints::text_values::copy_help(&expected, &actual.ty, &field.value),
                ));
            }
            if self.types.needs_drop(&expected) && actual.mode == ParamMode::Own {
                if self.allow_moves {
                    mark_value_sources_moved(
                        self.program,
                        &field.value,
                        &mut self.scopes[scope].bindings,
                        self.types,
                        self.diagnostics,
                    );
                } else {
                    self.diagnostics.push(error(
                        self.program,
                        "SPX-O105",
                        "contract expression cannot transfer an owned record replacement",
                        field.value.span,
                    ));
                }
            } else if self.types.needs_drop(&expected)
                && actual.ty == expected
                && matches!(actual.mode, ParamMode::Borrow | ParamMode::Shared)
            {
                self.diagnostics.push(error(
                    self.program,
                    "SPX-O108",
                    "cannot move an owned replacement through a borrowed or shared value",
                    field.value.span,
                ));
            }
        }
        let next = index + 1;
        if fields.get(next).is_some() {
            self.frames.push(VerifierFrame::PrepareUpdateField {
                expression,
                base_type,
                fields,
                declared_fields,
                scope,
                index: next,
                supplied,
            });
        } else {
            self.values.push(Some(CheckedValue::returned(
                base_type.clone(),
                self.types.needs_drop(&base_type),
            )));
        }
        Ok(())
    }
}
