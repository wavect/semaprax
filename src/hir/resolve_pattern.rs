//! Match pattern lowering and refutable-match admission.

use std::collections::BTreeMap;

use crate::ast::Span;
use crate::diagnostic::Diagnostic;

use super::expr_nodes::{
    PatternValue, ResolvedMatchPattern, ResolvedRecordMatchFieldPattern,
    ResolvedRecordMatchPatternField,
};
use super::ids::{DeclarationId, FunctionExecutionId, ValueId};
use super::monomorphize::substitute_type;
use super::nodes::{
    resolver_admits_direct_owned_variant, resolver_admits_flat_owned_byte_variant, DeclarationKind,
    OwnershipMode, ResolvedBinding, ResolvedFieldDeclaration, ResolvedMatchMode, ResolvedType,
};
use super::{Binding, Resolver};

impl Resolver<'_, '_> {
    pub(super) fn validate_match_ownership(
        &self,
        function: &FunctionExecutionId,
        scrutinee: &super::ResolvedExpr,
        kind: DeclarationKind,
        mode: ResolvedMatchMode,
        span: Span,
    ) -> Result<(), Diagnostic> {
        let template_owned = matches!(function, FunctionExecutionId::Monomorphic(owner)
            if self.source_functions_with_id(owner.as_str()).any(|candidate| !candidate.payload().type_parameters.is_empty())
            && super::type_reachability::is_nested_owned_byte_record_template(
                &self.declarations, &scrutinee.ty, owner,
                self.source_functions_with_id(owner.as_str()).next()
                    .map_or(0, |candidate| candidate.payload().type_parameters.len())));
        let template_variant = matches!(function,FunctionExecutionId::Monomorphic(owner) if self.source_functions_with_id(owner.as_str()).next().is_some_and(|candidate|super::generic_variant::slot(&self.declarations,&scrutinee.ty,owner,candidate.payload().type_parameters.len())));
        let facts = self.declarations.type_flags(&scrutinee.ty);
        let symbolic_copy = matches!(function, FunctionExecutionId::Monomorphic(owner)
            if self.source_functions_with_id(owner.as_str()).next().is_some_and(|candidate| {
                let count = candidate.payload().type_parameters.len();
                super::generic_result::option_slot(&scrutinee.ty, owner, count)
                    || super::copy_record_collection::match_slot(&self.declarations, &scrutinee.ty, owner, count)
            }));
        let copy = symbolic_copy || facts.as_ref().is_some_and(|facts| facts.copy);
        let owned = template_owned
            || template_variant
            || facts
                .as_ref()
                .is_some_and(|facts| facts.needs_drop && !facts.copy);
        let valid = match (kind, mode) {
            (DeclarationKind::Variant, ResolvedMatchMode::Value) => {
                copy && scrutinee.ownership == OwnershipMode::Value
            }
            (DeclarationKind::Variant, ResolvedMatchMode::Own) => {
                (template_variant
                    || resolver_admits_flat_owned_byte_variant(&self.declarations, &scrutinee.ty)
                    || resolver_admits_direct_owned_variant(&self.declarations, &scrutinee.ty))
                    && owned
                    && scrutinee.ownership == OwnershipMode::Own
            }
            (DeclarationKind::Variant, ResolvedMatchMode::Borrow) => {
                (template_variant
                    || resolver_admits_flat_owned_byte_variant(&self.declarations, &scrutinee.ty)
                    || resolver_admits_direct_owned_variant(&self.declarations, &scrutinee.ty)
                    || super::workspace_link::native_owner::resolver_ri06_regex_result(
                        self.program,
                        &scrutinee.ty,
                    ))
                    && owned
                    && matches!(
                        scrutinee.ownership,
                        OwnershipMode::Own | OwnershipMode::Borrow
                    )
                    && matches!(&scrutinee.kind,
                        super::ResolvedExprKind::Place(place) if place.projections.is_empty())
            }
            (DeclarationKind::Record, ResolvedMatchMode::Value) => {
                copy && scrutinee.ownership == OwnershipMode::Value
            }
            (DeclarationKind::Record, ResolvedMatchMode::Own) => {
                owned && scrutinee.ownership == OwnershipMode::Own
            }
            (DeclarationKind::Record, ResolvedMatchMode::Borrow) => {
                owned
                    && matches!(
                        scrutinee.ownership,
                        OwnershipMode::Own | OwnershipMode::Borrow
                    )
                    && matches!(scrutinee.kind, super::ResolvedExprKind::Place(_))
            }
            _ => false,
        };
        if valid {
            return Ok(());
        }
        let subject = if kind == DeclarationKind::Variant {
            "admitted variant"
        } else {
            "record"
        };
        Err(self.error(
            "SPX-O117",
            format!("match ownership mode disagrees with the {subject} scrutinee"),
            span,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn resolve_record_match_pattern(
        &self,
        function: &FunctionExecutionId,
        expected: &ResolvedType,
        type_name: &str,
        fields: &[crate::ast::RecordMatchPatternField],
        bindings: &mut BTreeMap<String, Binding>,
        path: &str,
        span: Span,
        mode: ResolvedMatchMode,
    ) -> Result<ResolvedMatchPattern, Diagnostic> {
        let expected_root = expected;
        let exact_recursive = mode != ResolvedMatchMode::Value
            && super::type_reachability::is_nested_nonflat_owned_byte_record(
                &self.declarations,
                expected,
            );
        enum Frame<'a> {
            Enter {
                expected: ResolvedType,
                type_name: &'a str,
                fields: &'a [crate::ast::RecordMatchPatternField],
                path: String,
                span: Span,
            },
            Fields {
                expected: ResolvedType,
                record: DeclarationId,
                arguments: Vec<ResolvedType>,
                templates: &'a [ResolvedFieldDeclaration],
                fields: &'a [crate::ast::RecordMatchPatternField],
                index: usize,
                resolved: Vec<ResolvedRecordMatchPatternField>,
                path: String,
            },
            AfterNested {
                expected: ResolvedType,
                record: DeclarationId,
                arguments: Vec<ResolvedType>,
                templates: &'a [ResolvedFieldDeclaration],
                fields: &'a [crate::ast::RecordMatchPatternField],
                index: usize,
                resolved: Vec<ResolvedRecordMatchPatternField>,
                path: String,
                field: DeclarationId,
            },
        }
        let mut frames = vec![Frame::Enter {
            expected: expected.clone(),
            type_name,
            fields,
            path: path.to_owned(),
            span,
        }];
        let mut results = Vec::new();
        while let Some(frame) = frames.pop() {
            match frame {
                Frame::Enter {
                    expected,
                    type_name,
                    fields,
                    path,
                    span,
                } => {
                    let ResolvedType::Nominal {
                        declaration: record,
                        arguments,
                    } = &expected
                    else {
                        return Err(self.error(
                            "SPX-H001",
                            "record pattern has a non-record concrete instance",
                            span,
                        ));
                    };
                    if self.declarations.type_id(type_name) != Some(record)
                        || self
                            .declarations
                            .declaration(record)
                            .is_none_or(|item| item.kind != DeclarationKind::Record)
                    {
                        return Err(self.error(
                            "SPX-H001",
                            format!("record pattern `{type_name}` does not match `{record}`"),
                            span,
                        ));
                    }
                    let templates = self.declarations.record_fields(record).ok_or_else(|| {
                        self.error("SPX-H006", "record pattern has no fields", span)
                    })?;
                    let record = record.clone();
                    let arguments = arguments.clone();
                    frames.push(Frame::Fields {
                        expected,
                        record,
                        arguments,
                        templates,
                        fields,
                        index: 0,
                        resolved: Vec::with_capacity(fields.len()),
                        path,
                    });
                }
                Frame::Fields {
                    expected,
                    record,
                    arguments,
                    templates,
                    fields,
                    index,
                    mut resolved,
                    path,
                } => {
                    let Some(field) = fields.get(index) else {
                        results.push(ResolvedMatchPattern::Record {
                            record,
                            instance: expected,
                            fields: resolved,
                        });
                        continue;
                    };
                    let field_id = self
                        .declarations
                        .field_id(&record, &field.name)
                        .cloned()
                        .ok_or_else(|| {
                            self.error(
                                "SPX-H001",
                                format!(
                                    "unresolved record pattern field `{record}.{}`",
                                    field.name
                                ),
                                field.span,
                            )
                        })?;
                    let template = templates
                        .iter()
                        .find(|candidate| candidate.id == field_id)
                        .ok_or_else(|| {
                            self.error(
                                "SPX-H006",
                                format!("record pattern field `{field_id}` has no template"),
                                field.span,
                            )
                        })?;
                    let field_ty = substitute_type(&template.ty, &record, &arguments)?;
                    let field_path = format!("{path}.field.{index}");
                    match &field.pattern {
                        crate::ast::RecordMatchFieldPattern::Binding { name, span } => {
                            if exact_recursive
                                && !(mode == ResolvedMatchMode::Own
                                    && super::owned_record_subtree::admitted(
                                        &self.declarations,
                                        expected_root,
                                        &field_ty,
                                    ))
                                && !crate::map_ops::is_collection(&field_ty)
                                && matches!(
                                    &field_ty,
                                    ResolvedType::Nominal { declaration, .. }
                                        if self
                                            .declarations
                                            .declaration(declaration)
                                            .is_some_and(|item| item.kind == DeclarationKind::Record)
                                )
                            {
                                return Err(self.error(
                                    "SPX-O117",
                                    "nested owned-record fields require recursive record patterns",
                                    *span,
                                ));
                            }
                            let ownership = self.function_expression_ownership(
                                function,
                                &field_ty,
                                match mode {
                                    ResolvedMatchMode::Own => OwnershipMode::Own,
                                    ResolvedMatchMode::Borrow => OwnershipMode::Borrow,
                                    ResolvedMatchMode::Value => OwnershipMode::Value,
                                },
                                *span,
                            )?;
                            let binding = ResolvedBinding {
                                id: ValueId::local(function, &format!("{field_path}.binding")),
                                name: name.clone(),
                                ownership,
                                ty: field_ty.clone(),
                                span: *span,
                            };
                            bindings.insert(
                                name.clone(),
                                Binding {
                                    traversal_row: None,
                                    id: binding.id.clone(),
                                    ty: field_ty,
                                    ownership,
                                    mutable: false,
                                },
                            );
                            resolved.push(ResolvedRecordMatchPatternField {
                                field: field_id,
                                pattern: ResolvedRecordMatchFieldPattern::Binding(binding),
                            });
                            frames.push(Frame::Fields {
                                expected,
                                record,
                                arguments,
                                templates,
                                fields,
                                index: index + 1,
                                resolved,
                                path,
                            });
                        }
                        crate::ast::RecordMatchFieldPattern::Wildcard { span } => {
                            if exact_recursive
                                && self
                                    .declarations
                                    .type_flags(&field_ty)
                                    .is_some_and(|facts| facts.needs_drop)
                            {
                                return Err(self.error(
                                    "SPX-O117",
                                    "exact owned-record patterns cannot wildcard an owned field",
                                    *span,
                                ));
                            }
                            resolved.push(ResolvedRecordMatchPatternField {
                                field: field_id,
                                pattern: ResolvedRecordMatchFieldPattern::Wildcard,
                            });
                            frames.push(Frame::Fields {
                                expected,
                                record,
                                arguments,
                                templates,
                                fields,
                                index: index + 1,
                                resolved,
                                path,
                            });
                        }
                        crate::ast::RecordMatchFieldPattern::Record {
                            type_name,
                            fields: nested,
                            span,
                            ..
                        } => {
                            frames.push(Frame::AfterNested {
                                expected,
                                record,
                                arguments,
                                templates,
                                fields,
                                index,
                                resolved,
                                path: path.clone(),
                                field: field_id,
                            });
                            frames.push(Frame::Enter {
                                expected: field_ty,
                                type_name,
                                fields: nested,
                                path: format!("{field_path}.record"),
                                span: *span,
                            });
                        }
                    }
                }
                Frame::AfterNested {
                    expected,
                    record,
                    arguments,
                    templates,
                    fields,
                    index,
                    mut resolved,
                    path,
                    field,
                } => {
                    let ResolvedMatchPattern::Record {
                        record: nested_record,
                        instance,
                        fields: nested_fields,
                    } = results.pop().expect("nested record result retained")
                    else {
                        unreachable!("nested resolver returns a record pattern")
                    };
                    resolved.push(ResolvedRecordMatchPatternField {
                        field,
                        pattern: ResolvedRecordMatchFieldPattern::Record {
                            record: nested_record,
                            instance,
                            fields: nested_fields,
                        },
                    });
                    frames.push(Frame::Fields {
                        expected,
                        record,
                        arguments,
                        templates,
                        fields,
                        index: index + 1,
                        resolved,
                        path,
                    });
                }
            }
        }
        Ok(results.pop().expect("root record pattern result retained"))
    }

    /// Refutable Match v1 admission over a Copy-scalar scrutinee: literal
    /// patterns must compare against exactly the scrutinee type
    /// (`SPX-T255`), or-patterns stay flat and same-typed (`SPX-M105`),
    /// aggregate patterns never mix with scalar scrutinees (`SPX-H001`), and
    /// a refutable match requires one trailing irrefutable guard-free
    /// catch-all arm (`SPX-T257`).
    pub(super) fn validate_refutable_match_admission(
        &self,
        scrutinee: &ResolvedType,
        arms: &[crate::ast::MatchArm],
    ) -> Result<(), Diagnostic> {
        for arm in arms {
            match &arm.pattern {
                crate::ast::MatchPattern::Wildcard { .. }
                | crate::ast::MatchPattern::Binding { .. } => {}
                crate::ast::MatchPattern::Literal { value, span } => {
                    if PatternValue::from_ast(*value).ty() != *scrutinee {
                        return Err(self.error(
                            "SPX-T255",
                            format!(
                                "literal pattern of type `{}` cannot match a `{}` scrutinee; \
                                 pattern literals compare against exactly their own type",
                                value.type_text(),
                                scrutinee.identity_key()
                            ),
                            *span,
                        ));
                    }
                }
                crate::ast::MatchPattern::Or { alternatives, span } => {
                    let mut alternative_type: Option<&'static str> = None;
                    for alternative in alternatives {
                        let crate::ast::MatchPattern::Literal { value, span } = alternative else {
                            return Err(self.error(
                                "SPX-M105",
                                "or-patterns admit only literal alternatives in v1",
                                alternative.span(),
                            ));
                        };
                        if PatternValue::from_ast(*value).ty() != *scrutinee {
                            return Err(self.error(
                                "SPX-T255",
                                format!(
                                    "literal pattern of type `{}` cannot match a `{}` scrutinee; \
                                     pattern literals compare against exactly their own type",
                                    value.type_text(),
                                    scrutinee.identity_key()
                                ),
                                *span,
                            ));
                        }
                        let type_text = value.type_text();
                        match alternative_type {
                            None => alternative_type = Some(type_text),
                            Some(seen) if seen == type_text => {}
                            Some(seen) => {
                                return Err(self.error(
                                    "SPX-M105",
                                    format!(
                                        "or-pattern mixes `{seen}` and `{type_text}` literal \
                                         alternatives; all alternatives must share one type"
                                    ),
                                    *span,
                                ));
                            }
                        }
                    }
                    if alternatives.is_empty() {
                        return Err(self.error(
                            "SPX-M105",
                            "or-pattern needs at least one literal alternative",
                            *span,
                        ));
                    }
                }
                crate::ast::MatchPattern::Variant { span, .. }
                | crate::ast::MatchPattern::Record { span, .. } => {
                    return Err(self.error(
                        "SPX-H001",
                        "aggregate pattern has a Copy-scalar scrutinee",
                        *span,
                    ));
                }
            }
        }
        let last = arms.last().expect("match always has arm syntax");
        let catch_all = matches!(
            &last.pattern,
            crate::ast::MatchPattern::Wildcard { .. } | crate::ast::MatchPattern::Binding { .. }
        );
        if !catch_all || last.guard.is_some() {
            return Err(self.error(
                "SPX-T257",
                "refutable match requires a trailing irrefutable catch-all arm \
                 (`_` or a binding) without a guard",
                last.span,
            ));
        }
        Ok(())
    }
}
