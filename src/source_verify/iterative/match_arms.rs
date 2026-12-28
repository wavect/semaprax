//! Record, variant, and scalar match arm frames: per-arm scope handling and
//! the joins that produce the match's value.

use crate::ast::{MatchMode, MatchPattern, ParamMode, Type};
use crate::diagnostic::Diagnostic;
use crate::source_verify::binding::{Availability, Binding};
use crate::source_verify::declared_type::generic_function_has_owned_record_composition;
use crate::source_verify::diagnostics::{
    error, reject_aggregate_match_result, reject_native_unit_value, source_identifier,
};
use crate::source_verify::loans::merge_moved;
use crate::source_verify::place::{join_definitely_partial, join_moved_places};
use crate::source_verify::private_names::{missing_case, type_name};
use crate::source_verify::scope::{
    ScalarMatchState, VariantMatchState, VerifierFrame, VerifierScope,
};
use crate::source_verify::type_table::TypeTable;
use crate::source_verify::variant_or::{
    check_variant_or_pattern, VariantOrContext, AGGREGATE_REFUTABLE_HELP,
};
use crate::source_verify::IterativeVerifier;
use std::collections::{BTreeSet, HashMap, HashSet};

#[cfg(test)]
mod arms_before_799;
mod refused_patterns;

impl<'a, 'v, 'p> IterativeVerifier<'a, 'v, 'p> {
    pub(super) fn frame_resume_record_match_arm(
        &mut self,
        arm: &'p crate::ast::MatchArm,
        parent_scope: usize,
        arm_scope: usize,
        outer_names: Vec<String>,
        owns_record_input: bool,
    ) -> Result<(), Diagnostic> {
        #[cfg(test)]
        if self.operators_before_799 {
            return self.before_match_799_frame_resume_record_match_arm(
                arm,
                parent_scope,
                arm_scope,
                outer_names,
                owns_record_input,
            );
        }
        if arm_scope + 1 != self.scopes.len() {
            return Err(Diagnostic::io(
                "SPX-H006",
                "record match arm scope is not the active child",
            ));
        }
        let result = self.values.pop().unwrap_or(None);
        if let Some(value) = &result {
            reject_native_unit_value(self.program, &arm.value, value, self.diagnostics);
        }
        let arm_bindings = self
            .scopes
            .pop()
            .expect("record arm scope is active")
            .bindings;
        merge_moved(
            &mut self.scopes[parent_scope].bindings,
            &arm_bindings,
            &outer_names,
        );
        let generic_template = self.functions.get(self.current.name()).copied();
        let generic_owned_result = generic_template.is_some_and(|function| {
            generic_function_has_owned_record_composition(function.payload(), self.types)
        });
        if result.as_ref().is_some_and(|value| {
            value.ty!=Type::Never && (!matches!(value.ty, Type::I64 | Type::Bool) || value.mode != ParamMode::Value)
                && !(generic_template.is_some_and(|function| function.payload().type_parameters.is_empty())
                    && (value.mode == ParamMode::Value || owns_record_input)
                    && crate::source_verify::declared_type::ordinary_record_match_result(&value.ty, value.mode, self.types))
                && !(generic_owned_result
                    && (((value.ty == self.current.payload().return_type || (self.types.is_nested_owned_byte_record(&value.ty) || crate::source_verify::declared_type::string_record::runtime_admitted(&value.ty, self.types))) && value.mode == ParamMode::Own)
                        || (value.mode == ParamMode::Value
                            && (crate::source_verify::type_table::owned_byte_record_copy_field_is_admitted(&value.ty)
                                || matches!(&value.ty, Type::Named { name, arguments }
                                    if arguments.is_empty() && generic_template.is_some_and(|function| function.payload().type_parameters.iter().any(|parameter| parameter.name == *name)))))))
        }) {
            self.diagnostics.push(error(
                self.program,
                "SPX-T216",
                "record match arm must return a Copy i64 or bool value",
                arm.value.span,
            ));
            self.values.push(None);
        } else {
            self.values.push(result);
        }
        Ok(())
    }

    pub(super) fn frame_prepare_variant_match_arm(
        &mut self,
        mut state: VariantMatchState<'p>,
    ) -> Result<(), Diagnostic> {
        #[cfg(test)]
        if self.operators_before_799 {
            return self.before_match_799_frame_prepare_variant_match_arm(state);
        }
        #[cfg(test)]
        if self.recovery_legacy {
            return self.recovery_old_frame_prepare_variant_match_arm(state);
        }
        if state.index >= state.arms.len() {
            if !state.wildcard_seen {
                if let (Some(variant_name), Some(cases)) =
                    (state.variant_name.as_ref(), state.declared_cases)
                {
                    if let Some(missing) = cases
                        .iter()
                        .find(|case| !state.covered.contains(&case.name))
                    {
                        self.diagnostics.push(missing_case(
                            self.program,
                            self.types,
                            variant_name,
                            missing,
                            crate::source_verify::private_names::PatternCoverage {
                                cases,
                                covered: &state.covered,
                                bindings: &state.baseline,
                                functions: self.functions,
                            },
                            state.expression.span,
                        ));
                    }
                }
            }
            if let Some((first, rest)) = state.arm_states.split_first() {
                let mut joined = first.clone();
                for branch in rest {
                    for name in &state.outer_names {
                        if let (Some(joined_binding), Some(branch_binding)) =
                            (joined.get_mut(name), branch.get(name))
                        {
                            joined_binding.availability = joined_binding
                                .availability
                                .join(branch_binding.availability);
                            joined_binding.moved_places =
                                join_moved_places(joined_binding, branch_binding);
                            joined_binding.definitely_partial =
                                join_definitely_partial(joined_binding, branch_binding);
                        }
                    }
                }
                merge_moved(
                    &mut self.scopes[state.parent_scope].bindings,
                    &joined,
                    &state.outer_names,
                );
            }
            self.values
                .push(if state.variant_name.refused_input().is_some() {
                    None
                } else {
                    state.result
                });
            return Ok(());
        }
        let arm = &state.arms[state.index];
        let arm_scope = self.scopes.len();
        self.recovery.fork(Some(state.parent_scope), arm_scope);
        self.scopes.push(VerifierScope {
            bindings: state.baseline.clone(),
            local_borrow_count: state
                .baseline
                .values()
                .filter(|binding| binding.borrow_origin.is_some())
                .count(),
        });
        if let Some(origin) = state.variant_name.refused_input() {
            self.prepare_refused_match_pattern(
                &arm.pattern,
                arm_scope,
                origin,
                &mut state.covered,
                state.wildcard_seen,
                arm.guard.is_none(),
            );
            if matches!(
                arm.pattern,
                MatchPattern::Wildcard { .. } | MatchPattern::Binding { .. }
            ) && arm.guard.is_none()
            {
                state.wildcard_seen = true;
            }
        } else {
            match &arm.pattern {
                MatchPattern::Wildcard { span } => {
                    if state.mode != MatchMode::Value {
                        self.diagnostics.push(error(
                            self.program,
                            "SPX-O117",
                            "explicit ownership variant match requires every case pattern",
                            *span,
                        ));
                    }
                    if state.wildcard_seen
                        || state
                            .declared_cases
                            .is_some_and(|cases| state.covered.len() == cases.len())
                    {
                        self.diagnostics.push(error(
                            self.program,
                            "SPX-M102",
                            "unreachable wildcard match arm",
                            *span,
                        ));
                    }
                    state.wildcard_seen = arm.guard.is_none();
                }
                MatchPattern::Variant {
                    type_name,
                    case_name,
                    fields,
                    span,
                    ..
                } => {
                    let checkpoint = self.recovery.checkpoint(self.diagnostics);
                    let compatible = state.variant_name.as_deref() == Some(type_name);
                    let declared_case = compatible
                        .then_some(state.declared_cases)
                        .flatten()
                        .and_then(|cases| cases.iter().find(|case| case.name == *case_name));
                    if declared_case.is_none() {
                        let diagnostic = error(
                        self.program,
                        "SPX-M103",
                        format!(
                            "pattern `{type_name}::{case_name}` is incompatible with the match scrutinee"
                        ),
                        *span,
                    );
                        self.diagnostics.push(
                            match compatible
                                .then_some(state.declared_cases)
                                .flatten()
                                .and_then(|cases| {
                                    crate::source_verify::hints::nearest_variant_case_name(
                                        case_name, cases,
                                    )
                                }) {
                                Some(nearest) => diagnostic.with_help(format!(
                                    "did you mean `{type_name}::{nearest} {{ ... }}`?"
                                )),
                                None => diagnostic,
                            },
                        );
                    } else if state.wildcard_seen
                        || state.covered.contains(case_name)
                        || (arm.guard.is_none() && !state.covered.insert(case_name.clone()))
                    {
                        self.diagnostics.push(error(
                            self.program,
                            "SPX-M102",
                            format!("unreachable duplicate case `{type_name}::{case_name}`"),
                            *span,
                        ));
                    }
                    let mut supplied = HashSet::new();
                    let mut bindings = HashSet::new();
                    for field in fields {
                        let declared_field = declared_case.and_then(|case| {
                            case.fields
                                .iter()
                                .find(|candidate| candidate.name == field.name)
                        });
                        if !supplied.insert(field.name.as_str())
                            || (declared_case.is_some() && declared_field.is_none())
                        {
                            self.diagnostics.push(crate::source_verify::hints::members::field(error(self.program, "SPX-M104", format!("unknown or duplicate pattern field `{}` in `{type_name}::{case_name}`", field.name), field.span), &field.name, declared_case.map(|case| case.fields.as_slice()), fields.iter().map(|item| item.name.as_str())));
                        }
                        if !source_identifier(&field.binding)
                            || !bindings.insert(field.binding.as_str())
                            || self.scopes[arm_scope].bindings.contains_key(&field.binding)
                            || self.recovery.reads_refused(arm_scope, &field.binding)
                        {
                            self.diagnostics.push(error(
                                self.program,
                                "SPX-M104",
                                format!("invalid or duplicate pattern binding `{}`", field.binding),
                                field.binding_span,
                            ));
                            continue;
                        }
                        if let Some(declared_field) = declared_field {
                            let binding_ty = state
                                .variant_name
                                .as_ref()
                                .and_then(|name| {
                                    self.types.declaration(name).and_then(|declaration| {
                                        TypeTable::substitute_variant_type(
                                            declaration,
                                            &state.variant_arguments,
                                            &declared_field.ty,
                                        )
                                    })
                                })
                                .unwrap_or_else(|| declared_field.ty.clone());
                            let binding_mode = if self.types.needs_drop(&binding_ty) {
                                match state.mode {
                                    MatchMode::Own => ParamMode::Own,
                                    MatchMode::Borrow => ParamMode::Borrow,
                                    MatchMode::Value => ParamMode::Value,
                                }
                            } else {
                                ParamMode::Value
                            };
                            self.scopes[arm_scope].bindings.insert(
                                field.binding.clone(),
                                Binding {
                                    contract_local: false,
                                    traversal_row: None,
                                    ty: binding_ty,
                                    mode: binding_mode,
                                    availability: Availability::Available,
                                    moved_places: HashMap::new(),
                                    definitely_partial: HashSet::new(),
                                    native_unit_discard: false,
                                    mutable: false,
                                    active_loans: BTreeSet::new(),
                                    borrow_origin: None,
                                },
                            );
                        } else {
                            self.recovery.refused_let(
                                arm_scope,
                                &field.binding,
                                checkpoint,
                                self.diagnostics,
                            );
                        }
                    }
                    if let Some(declared_case) = declared_case {
                        for field in &declared_case.fields {
                            if !supplied.contains(field.name.as_str()) {
                                self.diagnostics.push(error(self.program, "SPX-M104", format!("pattern `{type_name}::{case_name}` is missing payload field `{}`", field.name), *span));
                            }
                        }
                    }
                }
                MatchPattern::Record { span, .. } => self.diagnostics.push(error(
                    self.program,
                    "SPX-M103",
                    "record pattern is incompatible with a variant scrutinee",
                    *span,
                )),
                MatchPattern::Or { alternatives, span } => {
                    let context = VariantOrContext {
                        variant_name: state.variant_name.as_deref(),
                        declared_cases: state.declared_cases,
                        mode: state.mode,
                        wildcard_seen: state.wildcard_seen,
                    };
                    let mut covered = state.covered.clone();
                    check_variant_or_pattern(
                        self.program,
                        alternatives,
                        *span,
                        &context,
                        &mut |case| covered.insert(case.to_owned()),
                        self.diagnostics,
                    );
                    if arm.guard.is_none() {
                        state.covered = covered;
                    }
                }
                MatchPattern::Literal { span, .. } | MatchPattern::Binding { span, .. } => {
                    self.diagnostics.push(
                        error(
                            self.program,
                            "SPX-T254",
                            "refutable patterns are incompatible with an aggregate variant \
                         scrutinee",
                            *span,
                        )
                        .with_help(AGGREGATE_REFUTABLE_HELP),
                    );
                }
            }
        }
        let next = if let Some(guard) = &arm.guard {
            if state.variant_name.refused_input().is_none()
                && !crate::source_verify::variant_guards::guard_shape(
                    guard,
                    &self.scopes[arm_scope].bindings,
                )
            {
                self.diagnostics.push(error(
                    self.program,
                    "SPX-T254",
                    "Copy variant guards require an ordinary Boolean expression without yield, closure, unsafe or residual propagation",
                    guard.span,
                ));
            }
            state.guard_pending = true;
            guard.as_ref()
        } else {
            &arm.value
        };
        self.frames
            .push(VerifierFrame::ResumeVariantMatchArm { state, arm_scope });
        self.frames.push(VerifierFrame::Enter {
            expression: next,
            scope: arm_scope,
        });
        Ok(())
    }

    pub(super) fn frame_resume_variant_match_arm(
        &mut self,
        mut state: VariantMatchState<'p>,
        arm_scope: usize,
    ) -> Result<(), Diagnostic> {
        #[cfg(test)]
        if self.operators_before_799 {
            return self.before_match_799_frame_resume_variant_match_arm(state, arm_scope);
        }
        if arm_scope + 1 != self.scopes.len() {
            return Err(Diagnostic::io(
                "SPX-H006",
                "variant match arm scope is not the active child",
            ));
        }
        let arm = &state.arms[state.index];
        if state.guard_pending {
            let guard_value = self.values.pop().unwrap_or(None);
            if let Some(value) = guard_value {
                if (value.ty != Type::Bool
                    && !self
                        .recovery
                        .explains(arm.guard.as_ref().expect("guard retained"), &Type::Bool))
                    || value.mode != ParamMode::Value
                {
                    self.diagnostics.push(error(
                        self.program,
                        "SPX-T256",
                        format!("match guard must be bool; received {}", value.ty),
                        arm.guard.as_ref().expect("guard retained").span,
                    ));
                }
            }
            if state.variant_name.refused_input().is_none()
                && !crate::source_verify::variant_guards::ownership_unchanged(
                    &state.baseline,
                    &self.scopes[arm_scope].bindings,
                )
            {
                self.diagnostics.push(error(
                    self.program,
                    "SPX-T254",
                    "Copy variant guard changes surrounding ownership",
                    arm.guard.as_ref().expect("guard retained").span,
                ));
            }
            state.guard_pending = false;
            self.frames
                .push(VerifierFrame::ResumeVariantMatchArm { state, arm_scope });
            self.frames.push(VerifierFrame::Enter {
                expression: &arm.value,
                scope: arm_scope,
            });
            return Ok(());
        }
        let arm_value = self.values.pop().unwrap_or(None);
        let exits = arm_value
            .as_ref()
            .is_some_and(|value| value.ty == Type::Never)
            && crate::ast::returns_only(&arm.value);
        // `SPX-O111` already refused the whole match with its rewrite.
        let plain_owned = state.mode == MatchMode::Value && state.needs_drop;
        let collection_result = |ty: &Type, mode: ParamMode| {
            state.variant_name.as_ref().is_some_and(|name| {
                crate::source_verify::declared_type::collection_outcome::match_result(
                    self.types,
                    &Type::Named {
                        name: name.clone(),
                        arguments: state.variant_arguments.clone(),
                    },
                    state.mode,
                    ty,
                    mode,
                )
            })
        };
        let flat_record_result = |ty: &Type, mode: ParamMode| {
            state.mode == MatchMode::Value
                && mode == ParamMode::Value
                && !state.needs_drop
                && crate::source_verify::copy_record_source_admitted(self.program, ty)
                && state.variant_name.as_ref().is_some_and(|name| {
                    crate::loop_calls::ast_copy_variant(
                        self.program,
                        &Type::Named {
                            name: name.clone(),
                            arguments: state.variant_arguments.clone(),
                        },
                    )
                })
        };
        if let Some(value) = &arm_value {
            reject_native_unit_value(self.program, &arm.value, value, self.diagnostics);
        }
        if state.variant_name.refused_input().is_none()
            || arm_value
                .as_ref()
                .is_some_and(|value| !matches!(value.ty, Type::Named { .. }))
        {
            if let Some(value) = &arm_value {
                if value.ty != Type::Never
                    && !plain_owned
                    && !flat_record_result(&value.ty, value.mode)
                    && !collection_result(&value.ty, value.mode)
                    && !crate::source_verify::declared_type::generic_variant::match_result(
                        self.functions
                            .get(self.current.name())
                            .map(|function| function.payload()),
                        self.types,
                        state.mode,
                        &value.ty,
                        value.mode,
                    )
                {
                    reject_aggregate_match_result(
                        self.program,
                        &arm.value,
                        value,
                        state.mode == MatchMode::Value,
                        self.diagnostics,
                    );
                }
            }
        }
        if let Some(arm_value) = arm_value {
            if arm_value.ty != Type::Never
                && state.needs_drop
                && !collection_result(&arm_value.ty, arm_value.mode)
                && !crate::source_verify::declared_type::generic_variant::match_result(
                    self.functions
                        .get(self.current.name())
                        .map(|function| function.payload()),
                    self.types,
                    state.mode,
                    &arm_value.ty,
                    arm_value.mode,
                )
                && !plain_owned
                && (!matches!(arm_value.ty, Type::I64 | Type::Bool)
                    || arm_value.mode != ParamMode::Value)
            {
                self.diagnostics.push(error(
                    self.program,
                    "SPX-T216",
                    "owned variant match arms must return a Copy i64 or bool value",
                    arm.value.span,
                ));
            }
            if let Some(expected) = &state.result {
                if expected.ty != Type::Never
                    && !plain_owned
                    && arm_value.ty != Type::Never
                    && (expected.ty != arm_value.ty || expected.mode != arm_value.mode)
                {
                    self.diagnostics.push(error(
                        self.program,
                        "SPX-T216",
                        format!(
                            "match arms return incompatible values: {} and {}",
                            type_name(self.program, self.types, &expected.ty),
                            type_name(self.program, self.types, &arm_value.ty)
                        ),
                        arm.value.span,
                    ));
                }
            }
            if state
                .result
                .as_ref()
                .is_none_or(|value| value.ty == Type::Never)
            {
                state.result = Some(arm_value);
            }
        }
        let bindings = self
            .scopes
            .pop()
            .expect("variant arm scope is active")
            .bindings;
        if !exits {
            state.arm_states.push(bindings);
        }
        state.index += 1;
        self.frames
            .push(VerifierFrame::PrepareVariantMatchArm(state));
        Ok(())
    }

    pub(super) fn frame_prepare_scalar_match_arm(
        &mut self,
        state: ScalarMatchState<'p>,
    ) -> Result<(), Diagnostic> {
        #[cfg(test)]
        if self.operators_before_799 {
            return self.before_match_799_frame_prepare_scalar_match_arm(state);
        }
        if state.index >= state.arms.len() {
            if let Some((first, rest)) = state.arm_states.split_first() {
                let mut joined = first.clone();
                for branch in rest {
                    for name in &state.outer_names {
                        if let (Some(joined_binding), Some(branch_binding)) =
                            (joined.get_mut(name), branch.get(name))
                        {
                            joined_binding.availability = joined_binding
                                .availability
                                .join(branch_binding.availability);
                            joined_binding.moved_places =
                                join_moved_places(joined_binding, branch_binding);
                            joined_binding.definitely_partial =
                                join_definitely_partial(joined_binding, branch_binding);
                        }
                    }
                }
                merge_moved(
                    &mut self.scopes[state.parent_scope].bindings,
                    &joined,
                    &state.outer_names,
                );
            }
            self.values.push(state.result);
            return Ok(());
        }
        let arm = &state.arms[state.index];
        let arm_scope = self.scopes.len();
        self.recovery.fork(Some(state.parent_scope), arm_scope);
        self.scopes.push(VerifierScope {
            bindings: state.baseline.clone(),
            local_borrow_count: state
                .baseline
                .values()
                .filter(|binding| binding.borrow_origin.is_some())
                .count(),
        });
        match &arm.pattern {
            MatchPattern::Wildcard { .. } => {}
            MatchPattern::Binding { name, span } => {
                if !source_identifier(name) || self.scopes[arm_scope].bindings.contains_key(name) {
                    self.diagnostics.push(error(
                        self.program,
                        "SPX-M104",
                        format!("invalid or duplicate pattern binding `{name}`"),
                        *span,
                    ));
                } else {
                    self.scopes[arm_scope].bindings.insert(
                        name.clone(),
                        Binding {
                            contract_local: false,
                            traversal_row: None,
                            ty: state.scrutinee_ty.clone(),
                            mode: ParamMode::Value,
                            availability: Availability::Available,
                            moved_places: HashMap::new(),
                            definitely_partial: HashSet::new(),
                            native_unit_discard: false,
                            mutable: false,
                            active_loans: BTreeSet::new(),
                            borrow_origin: None,
                        },
                    );
                }
            }
            // Literal/or diagnostics fired during admission; the
            // arm value still checks so downstream errors stay
            // deterministic.
            _ => {}
        }
        match &arm.guard {
            Some(guard) => {
                self.frames
                    .push(VerifierFrame::ResumeScalarMatchGuard { state, arm_scope });
                self.frames.push(VerifierFrame::Enter {
                    expression: guard.as_ref(),
                    scope: arm_scope,
                });
            }
            None => {
                self.frames
                    .push(VerifierFrame::ResumeScalarMatchArm { state, arm_scope });
                self.frames.push(VerifierFrame::Enter {
                    expression: &arm.value,
                    scope: arm_scope,
                });
            }
        }
        Ok(())
    }

    pub(super) fn frame_resume_scalar_match_guard(
        &mut self,
        state: ScalarMatchState<'p>,
        arm_scope: usize,
    ) -> Result<(), Diagnostic> {
        #[cfg(test)]
        if self.operators_before_799 {
            return self.before_match_799_frame_resume_scalar_match_guard(state, arm_scope);
        }
        if arm_scope + 1 != self.scopes.len() {
            return Err(Diagnostic::io(
                "SPX-H006",
                "scalar match guard scope is not the active child",
            ));
        }
        let guard_value = self.values.pop().unwrap_or(None);
        let arm = &state.arms[state.index];
        if let Some(value) = &guard_value {
            if (value.ty != Type::Bool
                && !arm
                    .guard
                    .as_ref()
                    .is_some_and(|guard| self.recovery.explains(guard, &Type::Bool)))
                || value.mode != ParamMode::Value
            {
                self.diagnostics.push(error(
                    self.program,
                    "SPX-T256",
                    format!("match guard must be bool; received {}", value.ty),
                    arm.guard.as_ref().map_or(arm.span, |guard| guard.span),
                ));
            }
        }
        // A guard that fails falls through to the arms after it, which start
        // from the state before the match: the guard may not give anything
        // away or move a part out, as for a Copy variant guard.
        if !crate::source_verify::variant_guards::ownership_unchanged(
            &state.baseline,
            &self.scopes[arm_scope].bindings,
        ) {
            self.diagnostics.push(
                error(
                    self.program,
                    "SPX-T254",
                    "match guard changes surrounding ownership",
                    arm.guard.as_ref().map_or(arm.span, |guard| guard.span),
                )
                .with_help(crate::source_verify::variant_guards::GUARD_HELP),
            );
        }
        self.frames
            .push(VerifierFrame::ResumeScalarMatchArm { state, arm_scope });
        self.frames.push(VerifierFrame::Enter {
            expression: &arm.value,
            scope: arm_scope,
        });
        Ok(())
    }

    pub(super) fn frame_resume_scalar_match_arm(
        &mut self,
        mut state: ScalarMatchState<'p>,
        arm_scope: usize,
    ) -> Result<(), Diagnostic> {
        #[cfg(test)]
        if self.operators_before_799 {
            return self.before_match_799_frame_resume_scalar_match_arm(state, arm_scope);
        }
        if arm_scope + 1 != self.scopes.len() {
            return Err(Diagnostic::io(
                "SPX-H006",
                "scalar match arm scope is not the active child",
            ));
        }
        let arm = &state.arms[state.index];
        let arm_value = self.values.pop().unwrap_or(None);
        let exits = arm_value
            .as_ref()
            .is_some_and(|value| value.ty == Type::Never)
            && crate::ast::returns_only(&arm.value);
        if let Some(value) = &arm_value {
            reject_native_unit_value(self.program, &arm.value, value, self.diagnostics);
            // A flat Copy record joins like a Copy variant: no arm owns a leaf.
            if value.mode != ParamMode::Value
                || !crate::source_verify::copy_record_source_admitted(self.program, &value.ty)
            {
                reject_aggregate_match_result(
                    self.program,
                    &arm.value,
                    value,
                    true,
                    self.diagnostics,
                );
            }
        }
        if let Some(arm_value) = arm_value {
            if let Some(expected) = &state.result {
                if expected.ty != Type::Never
                    && arm_value.ty != Type::Never
                    && (expected.ty != arm_value.ty || expected.mode != arm_value.mode)
                {
                    self.diagnostics
                        .push(crate::source_verify::hints::with_optional_help(
                            error(
                                self.program,
                                "SPX-T259",
                                format!(
                                    "match arms return incompatible values: {} and {}",
                                    type_name(self.program, self.types, &expected.ty),
                                    type_name(self.program, self.types, &arm_value.ty)
                                ),
                                arm.value.span,
                            ),
                            crate::source_verify::hints::text_values::branch_help(
                                &expected.ty,
                                &arm_value.ty,
                            ),
                        ));
                }
            }
            if state
                .result
                .as_ref()
                .is_none_or(|value| value.ty == Type::Never)
            {
                state.result = Some(arm_value);
            }
        }
        let bindings = self
            .scopes
            .pop()
            .expect("scalar arm scope is active")
            .bindings;
        if !exits {
            state.arm_states.push(bindings);
        }
        state.index += 1;
        self.frames
            .push(VerifierFrame::PrepareScalarMatchArm(state));
        Ok(())
    }
}
