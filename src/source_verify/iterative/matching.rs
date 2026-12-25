//! The match scrutinee frame: classifying the scrutinee and starting the
//! record, variant, or scalar arm state machine.

use crate::ast::{Expr, ExprKind, MatchMode, MatchPattern, ParamMode, Type};
use crate::diagnostic::Diagnostic;
use crate::source_verify::declared_type::check_record_pattern;
use crate::source_verify::diagnostics::{
    consumes_text_variant, error, reject_loop_match_scrutinee, reject_native_unit_value,
};
use crate::source_verify::loans::{activate_match_loan, mark_value_sources_moved};
use crate::source_verify::place::source_place;
use crate::source_verify::scope::{
    pattern_literal_type, ScalarMatchState, VariantMatchState, VerifierFrame, VerifierScope,
};
use crate::source_verify::variant_or::AGGREGATE_REFUTABLE_HELP;
use crate::source_verify::IterativeVerifier;
use std::collections::HashSet;

#[cfg(test)]
mod matching_before_799;

impl<'a, 'v, 'p> IterativeVerifier<'a, 'v, 'p> {
    pub(super) fn frame_resume_match_scrutinee(
        &mut self,
        checkpoint: crate::source_verify::recovery::Checkpoint,
        expression: &'p Expr,
        scrutinee: &'p Expr,
        arms: &'p [crate::ast::MatchArm],
        scope: usize,
    ) -> Result<(), Diagnostic> {
        #[cfg(test)]
        if self.operators_before_799 || self.recovery_legacy {
            return self
                .before_match_799_frame_resume_match_scrutinee(expression, scrutinee, arms, scope);
        }
        let match_mode = match &expression.kind {
            ExprKind::Match { mode, .. } => *mode,
            _ => unreachable!("match continuation has a non-match expression"),
        };
        let mut scrutinee_value = self.values.pop().unwrap_or(None);
        // A real value/ownership check still ran. Only its rejected declaration
        // shape is unavailable to dependent pattern resolution.
        if scrutinee_value.as_ref().is_some_and(|value| {
            self.recovery.view(scrutinee).is_some_and(|view| {
                crate::source_verify::declaration::record_shape::origin(
                    self.program,
                    self.types,
                    &value.ty,
                    self.diagnostics,
                ) == Some(view.origin)
            })
        }) {
            scrutinee_value = None;
        }
        let scrutinee_diagnostics = self.diagnostics.len();
        if let Some(value) = &scrutinee_value {
            reject_native_unit_value(self.program, scrutinee, value, self.diagnostics);
            let exact_owned_record_item = value.mode == ParamMode::Own
                && crate::source_verify::declared_type::owned_leaf_collection::runtime_element(
                    self.types, &value.ty,
                )
                && matches!(&scrutinee.kind, ExprKind::Var(name)
                    if self.owned_iterator_items.last().is_some_and(|item| item == name));
            if self.loop_depth != 0
                && !exact_owned_record_item
                && !consumes_text_variant(self.program, match_mode, value)
                && !crate::finite_owned_record_loop::source_permits(
                    self.current.payload(),
                    expression,
                )
            {
                reject_loop_match_scrutinee(
                    self.program,
                    self.types,
                    scrutinee,
                    value,
                    self.diagnostics,
                );
            }
        }
        if self.diagnostics.len() != scrutinee_diagnostics {
            scrutinee_value = None;
        }
        // Refutable Match v1: Copy-scalar scrutinees take the
        // literal/guard decision chain; every other type keeps
        // the pre-feature record/variant surfaces below.
        let scalar_scrutinee = match_mode == MatchMode::Value
            && scrutinee_value.as_ref().is_some_and(|value| {
                matches!(
                    value.ty,
                    Type::I64 | Type::I32 | Type::Char | Type::U8 | Type::Usize | Type::Bool
                ) && value.mode == ParamMode::Value
            });
        if scalar_scrutinee {
            let scrutinee_ty = scrutinee_value
                .as_ref()
                .map(|value| value.ty.clone())
                .expect("scalar scrutinee checked above");
            if arms.is_empty() {
                self.diagnostics.push(error(
                    self.program,
                    "SPX-M101",
                    "match has no arms",
                    expression.span,
                ));
                self.values.push(None);
                return Ok(());
            }
            for arm in arms.iter() {
                match &arm.pattern {
                    MatchPattern::Wildcard { .. } | MatchPattern::Binding { .. } => {}
                    MatchPattern::Literal { value, span } => {
                        if pattern_literal_type(*value) != scrutinee_ty {
                            self.diagnostics.push(error(
                                self.program,
                                "SPX-T255",
                                format!(
                                    "literal pattern of type `{}` cannot match a \
                                     `{}` scrutinee; pattern literals compare \
                                     against exactly their own type",
                                    value.type_text(),
                                    scrutinee_ty
                                ),
                                *span,
                            ));
                        }
                    }
                    MatchPattern::Or { alternatives, span } => {
                        let mut seen_type: Option<Type> = None;
                        for alternative in alternatives {
                            let MatchPattern::Literal { value, span } = alternative else {
                                self.diagnostics.push(error(
                                    self.program,
                                    "SPX-M105",
                                    "or-patterns admit only literal alternatives in v1",
                                    alternative.span(),
                                ));
                                continue;
                            };
                            if pattern_literal_type(*value) != scrutinee_ty {
                                self.diagnostics.push(error(
                                    self.program,
                                    "SPX-T255",
                                    format!(
                                        "literal pattern of type `{}` cannot match a \
                                         `{}` scrutinee; pattern literals compare \
                                         against exactly their own type",
                                        value.type_text(),
                                        scrutinee_ty
                                    ),
                                    *span,
                                ));
                            }
                            match &seen_type {
                                None => seen_type = Some(pattern_literal_type(*value)),
                                Some(seen) if *seen == pattern_literal_type(*value) => {}
                                Some(seen) => {
                                    self.diagnostics.push(error(
                                        self.program,
                                        "SPX-M105",
                                        format!(
                                            "or-pattern mixes `{seen}` and `{}` literal \
                                             alternatives",
                                            pattern_literal_type(*value)
                                        ),
                                        *span,
                                    ));
                                }
                            }
                        }
                        if alternatives.is_empty() {
                            self.diagnostics.push(error(
                                self.program,
                                "SPX-M105",
                                "or-pattern needs at least one literal alternative",
                                *span,
                            ));
                        }
                    }
                    MatchPattern::Variant { span, .. } | MatchPattern::Record { span, .. } => {
                        self.diagnostics.push(error(
                            self.program,
                            "SPX-M103",
                            "aggregate pattern is incompatible with a Copy-scalar \
                             scrutinee",
                            *span,
                        ));
                    }
                }
            }
            let last = arms.last().expect("empty checked above");
            let catch_all = matches!(
                &last.pattern,
                MatchPattern::Wildcard { .. } | MatchPattern::Binding { .. }
            );
            if !catch_all || last.guard.is_some() {
                self.diagnostics.push(error(
                    self.program,
                    "SPX-T257",
                    "refutable match requires a trailing irrefutable catch-all arm \
                     (`_` or a binding) without a guard",
                    last.span,
                ));
            }
            let outer_names = self.scopes[scope]
                .bindings
                .keys()
                .cloned()
                .collect::<Vec<_>>();
            self.frames
                .push(VerifierFrame::PrepareScalarMatchArm(ScalarMatchState {
                    expression,
                    arms,
                    parent_scope: scope,
                    index: 0,
                    scrutinee_ty: scrutinee_ty.clone(),
                    outer_names,
                    baseline: self.scopes[scope].bindings.clone(),
                    arm_states: Vec::new(),
                    result: None,
                }));
            return Ok(());
        }
        let refutable_syntax = arms.iter().any(|arm| {
            (arm.guard.is_some()
                && !scrutinee_value.as_ref().is_some_and(|value| {
                    value.mode == ParamMode::Value
                        && crate::source_verify::variant_guards::admission(
                            self.types,
                            &value.ty,
                            match_mode,
                            &arm.pattern,
                        )
                }))
                || (matches!(
                    &arm.pattern,
                    MatchPattern::Literal { .. }
                        | MatchPattern::Or { .. }
                        | MatchPattern::Binding { .. }
                ) && !arm.pattern.is_variant_or())
        });
        if refutable_syntax && scrutinee_value.is_some() {
            self.diagnostics.push(
                error(
                    self.program,
                    "SPX-T254",
                    "guards and literal/or/binding patterns require a Copy-scalar \
                     scrutinee (i64/i32/u8/char/bool)",
                    scrutinee.span,
                )
                .with_help(AGGREGATE_REFUTABLE_HELP),
            );
        }
        if scrutinee_value
            .as_ref()
            .is_some_and(|value| self.types.record_fields(&value.ty).is_some())
        {
            let scrutinee_value = scrutinee_value.expect("record checked above");
            let needs_drop = self.types.needs_drop(&scrutinee_value.ty);
            if match_mode != MatchMode::Value
                && self.types.contains_owned_bytes(&scrutinee_value.ty)
                && !(self.types.is_nested_owned_byte_record(&scrutinee_value.ty)
                    || crate::source_verify::declared_type::string_record::runtime_admitted(
                        &scrutinee_value.ty,
                        self.types,
                    ))
            {
                self.diagnostics.push(error(
                    self.program,
                    "SPX-O117",
                    "ownership-aware record pattern is outside the bounded nested owned-Bytes profile",
                    scrutinee.span,
                ));
            }
            match match_mode {
                MatchMode::Value => {
                    if needs_drop || scrutinee_value.mode != ParamMode::Value {
                        self.diagnostics.push(error(
                            self.program,
                            "SPX-O111",
                            "plain record match requires a Copy scrutinee",
                            scrutinee.span,
                        ));
                    }
                }
                MatchMode::Own => {
                    let recursive_profile =
                        (self.types.is_nested_owned_byte_record(&scrutinee_value.ty)
                            || crate::source_verify::declared_type::string_record::runtime_admitted(
                                &scrutinee_value.ty,
                                self.types,
                            ))
                            && !self.types.is_flat_owned_byte_record(&scrutinee_value.ty);
                    let nested_exact_place = !recursive_profile
                        || source_place(scrutinee, &self.scopes[scope].bindings, self.types)
                            .is_some_and(|place| place.projections.is_empty());
                    if !needs_drop || scrutinee_value.mode != ParamMode::Own || !nested_exact_place
                    {
                        let message = if recursive_profile {
                            "nested `match own` requires an exact named owned record place"
                        } else {
                            "`match own` requires an owned non-Copy record scrutinee"
                        };
                        self.diagnostics.push(error(
                            self.program,
                            "SPX-O117",
                            message,
                            scrutinee.span,
                        ));
                    } else if self.allow_moves {
                        mark_value_sources_moved(
                            self.program,
                            scrutinee,
                            &mut self.scopes[scope].bindings,
                            self.types,
                            self.diagnostics,
                        );
                    } else {
                        self.diagnostics.push(error(
                            self.program,
                            "SPX-O105",
                            "contract expression cannot consume a match scrutinee",
                            scrutinee.span,
                        ));
                    }
                }
                MatchMode::Borrow => {
                    if !needs_drop
                        || !matches!(scrutinee_value.mode, ParamMode::Own | ParamMode::Borrow)
                        || source_place(scrutinee, &self.scopes[scope].bindings, self.types)
                            .is_none_or(|place| !place.projections.is_empty())
                    {
                        self.diagnostics.push(error(
                            self.program,
                            "SPX-O117",
                            "`match borrow` requires a named owned or borrowed non-Copy record place",
                            scrutinee.span,
                        ));
                    }
                }
            }
            let Some((first, rest)) = arms.split_first() else {
                self.diagnostics.push(error(
                    self.program,
                    "SPX-M101",
                    format!(
                        "non-exhaustive match; missing record pattern for `{}`",
                        crate::source_verify::private_names::type_name(
                            self.program,
                            self.types,
                            &scrutinee_value.ty
                        )
                    ),
                    expression.span,
                ));
                self.values.push(None);
                return Ok(());
            };
            for arm in rest {
                self.diagnostics.push(error(
                    self.program,
                    "SPX-M102",
                    "unreachable arm after an irrefutable record pattern",
                    arm.pattern.span(),
                ));
            }
            let outer_names = self.scopes[scope]
                .bindings
                .keys()
                .cloned()
                .collect::<Vec<_>>();
            let arm_scope = self.scopes.len();
            self.recovery.fork(Some(scope), arm_scope);
            self.scopes.push(VerifierScope {
                bindings: self.scopes[scope].bindings.clone(),
                local_borrow_count: self.scopes[scope].local_borrow_count,
            });
            if match_mode == MatchMode::Borrow {
                if let Some(place) =
                    source_place(scrutinee, &self.scopes[scope].bindings, self.types)
                {
                    activate_match_loan(
                        &mut self.scopes[arm_scope].bindings,
                        &place,
                        expression.span,
                    );
                }
            }
            match &first.pattern {
                MatchPattern::Wildcard { span } if match_mode != MatchMode::Value => {
                    self.diagnostics.push(error(
                        self.program,
                        "SPX-O117",
                        "explicit ownership match requires an exact record pattern",
                        *span,
                    ));
                }
                MatchPattern::Wildcard { .. } => {}
                MatchPattern::Record {
                    type_name,
                    fields,
                    span,
                    ..
                } => check_record_pattern(
                    self.program,
                    type_name,
                    fields,
                    &scrutinee_value.ty,
                    &mut self.scopes[arm_scope].bindings,
                    self.types,
                    self.diagnostics,
                    *span,
                    match_mode,
                ),
                MatchPattern::Variant { .. } => self.diagnostics.push(error(
                    self.program,
                    "SPX-M103",
                    "variant pattern is incompatible with a record scrutinee",
                    first.pattern.span(),
                )),
                MatchPattern::Literal { .. }
                | MatchPattern::Or { .. }
                | MatchPattern::Binding { .. } => {
                    self.diagnostics.push(
                        error(
                            self.program,
                            "SPX-T254",
                            "refutable patterns are incompatible with an aggregate \
                             record scrutinee",
                            first.pattern.span(),
                        )
                        .with_help(AGGREGATE_REFUTABLE_HELP),
                    );
                }
            }
            self.frames.push(VerifierFrame::ResumeRecordMatchArm {
                owns_record_input: match_mode == MatchMode::Own
                    && scrutinee_value.mode == ParamMode::Own
                    && (self.types.is_nested_owned_byte_record(&scrutinee_value.ty)
                        || crate::source_verify::declared_type::string_record::runtime_admitted(
                            &scrutinee_value.ty,
                            self.types,
                        )),
                arm: first,
                parent_scope: scope,
                arm_scope,
                outer_names,
            });
            self.frames.push(VerifierFrame::Enter {
                expression: &first.value,
                scope: arm_scope,
            });
            return Ok(());
        }
        // Capture the selected child origin now; arm errors must never become
        // provenance for names whose scrutinee was refused earlier.
        let refused_input = if scrutinee_value.is_none() {
            match self.recovery.refusal_origin(checkpoint, self.diagnostics) {
                Some(origin) => Some(origin),
                None => {
                    let origin = self.diagnostics.len();
                    self.diagnostics.push(error(
                        self.program,
                        "SPX-M103",
                        "match scrutinee must be a Copy variant, received an invalid value",
                        scrutinee.span,
                    ));
                    Some(origin)
                }
            }
        } else {
            None
        };
        let variant_instance = scrutinee_value.as_ref().and_then(|value| match &value.ty {
            Type::Never => None,
            Type::Named { name, arguments } if self.types.variant_cases(&value.ty).is_some() => {
                Some((name.clone(), arguments.clone()))
            }
            Type::I64
            | Type::I32
            | Type::Char
            | Type::U8
            | Type::Usize
            | Type::ArrayU8(_)
            | Type::F32
            | Type::F64
            | Type::Bool
            | Type::String
            | Type::Bytes
            | Type::Str
            | Type::SliceU8
            | Type::StringMap
            | Type::OnceFunction
            | Type::OnceFunctionI64
            | Type::OnceFunctionI64Pair
            | Type::MutFunctionI64
            | Type::Function { .. }
            | Type::Named { .. } => None,
        });
        let variant_name = variant_instance.as_ref().map(|(name, _)| name.clone());
        let declared_cases = scrutinee_value
            .as_ref()
            .and_then(|value| self.types.variant_cases(&value.ty));
        if declared_cases.is_none() && scrutinee_value.is_some() {
            self.diagnostics.push(error(
                self.program,
                "SPX-M103",
                format!(
                    "match scrutinee must be a Copy variant, received {}",
                    scrutinee_value.as_ref().map_or_else(
                        || "an invalid value".to_owned(),
                        |value| crate::source_verify::private_names::type_name(
                            self.program,
                            self.types,
                            &value.ty
                        )
                    )
                ),
                scrutinee.span,
            ));
        }
        let variant_needs_drop = scrutinee_value
            .as_ref()
            .is_some_and(|value| self.types.needs_drop(&value.ty));
        if let Some(scrutinee_value) = &scrutinee_value {
            match match_mode {
                MatchMode::Value if variant_needs_drop => {
                    self.diagnostics
                        .push(crate::source_verify::plain_match::refusal(
                            self.program,
                            scrutinee,
                            scrutinee_value.mode,
                            declared_cases,
                            arms,
                        ));
                }
                MatchMode::Own
                    if !variant_needs_drop
                        || !(self.types.is_flat_owned_byte_variant(&scrutinee_value.ty)
                            || self.types.is_direct_owned_variant(&scrutinee_value.ty))
                        || scrutinee_value.mode != ParamMode::Own =>
                {
                    self.diagnostics.push(error(
                        self.program,
                        "SPX-O117",
                        "`match own` requires an owned admitted non-Copy variant scrutinee",
                        scrutinee.span,
                    ));
                }
                MatchMode::Own if self.allow_moves => mark_value_sources_moved(
                    self.program,
                    scrutinee,
                    &mut self.scopes[scope].bindings,
                    self.types,
                    self.diagnostics,
                ),
                MatchMode::Own => self.diagnostics.push(error(
                    self.program,
                    "SPX-O105",
                    "contract expression cannot consume a match scrutinee",
                    scrutinee.span,
                )),
                MatchMode::Borrow
                    if !variant_needs_drop
                        || !(self.types.is_flat_owned_byte_variant(&scrutinee_value.ty)
                            || self.types.is_direct_owned_variant(&scrutinee_value.ty)
                            || crate::native_rust_binding::admitted_regex_result(
                                self.program,
                                &scrutinee_value.ty,
                            ))
                        || !matches!(scrutinee_value.mode, ParamMode::Own | ParamMode::Borrow)
                        || source_place(scrutinee, &self.scopes[scope].bindings, self.types)
                            .is_none_or(|place| !place.projections.is_empty()) =>
                {
                    self.diagnostics.push(error(
                        self.program,
                        "SPX-O117",
                        "`match borrow` requires an unprojected named owned or borrowed admitted non-Copy variant place",
                        scrutinee.span,
                    ));
                }
                MatchMode::Borrow | MatchMode::Value => {}
            }
        }
        let outer_names = self.scopes[scope]
            .bindings
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        let mut baseline = self.scopes[scope].bindings.clone();
        if match_mode == MatchMode::Borrow {
            if let Some(place) = source_place(scrutinee, &self.scopes[scope].bindings, self.types) {
                if place.projections.is_empty() {
                    activate_match_loan(&mut baseline, &place, expression.span);
                }
            }
        }
        let state = VariantMatchState {
            expression,
            arms,
            parent_scope: scope,
            index: 0,
            outer_names,
            baseline,
            arm_states: Vec::new(),
            covered: HashSet::new(),
            wildcard_seen: false,
            result: None,
            variant_name: match variant_name {
                Some(name) => crate::source_verify::scope::VariantMatchName::Known(name),
                None => crate::source_verify::scope::VariantMatchName::Unknown(refused_input),
            },
            variant_arguments: variant_instance
                .map(|(_, arguments)| arguments)
                .unwrap_or_default(),
            declared_cases,
            mode: match_mode,
            needs_drop: variant_needs_drop,
            guard_pending: false,
        };
        self.frames
            .push(VerifierFrame::PrepareVariantMatchArm(state));
        Ok(())
    }
}
