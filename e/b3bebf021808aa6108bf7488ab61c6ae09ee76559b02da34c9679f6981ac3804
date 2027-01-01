//! Call, method call, `?`, and projection frames: argument resumption and
//! the ownership transfers at each call boundary.

use crate::ast::program_source::FunctionRef;
use crate::ast::{Expr, ExprKind, Function, ImportResult, ParamMode, Type};
use crate::diagnostic::{Diagnostic, RelatedLocation};
use crate::source_verify::arguments::{
    check_argument_ownership, release_borrowed_bytes_call_loans,
};
use crate::source_verify::binding::{Availability, CheckedValue, SourceLoanId};
use crate::source_verify::declared_type::{
    ordinary_option_argument, ordinary_result_arguments, sealed_outcome,
};
use crate::source_verify::diagnostics::{error, reject_native_unit_value};
use crate::source_verify::hints;
use crate::source_verify::loans::mark_value_sources_moved;
use crate::source_verify::place::source_place;
use crate::source_verify::private_names::type_name;
use crate::source_verify::scope::{VerifierCallTarget, VerifierFrame, VerifierFunctionSignature};
use crate::source_verify::type_table::{effective_record_fields, resolve_class_method};
use crate::source_verify::IterativeVerifier;

#[cfg(test)]
mod calls_before_components;
#[cfg(test)]
mod calls_before_extended;

/// The authored declaration of the parameter an argument was checked against.
fn parameter_site(function: &Function, index: usize) -> RelatedLocation {
    let param = &function.params[index];
    RelatedLocation::declared(&param.name, param.span).owned_by(&function.stable_id)
}

impl<'a, 'v, 'p> IterativeVerifier<'a, 'v, 'p> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn frame_resume_call_argument(
        &mut self,
        expression: &'p Expr,
        name: &'p str,
        args: &'p [Expr],
        scope: usize,
        index: usize,
        target: VerifierCallTarget<'p>,
        borrowed_bytes_loans: Vec<(String, SourceLoanId)>,
    ) -> Result<(), Diagnostic> {
        #[cfg(test)]
        if self.extended_before_799 {
            return self.before_extended_frame_resume_call_argument(
                expression,
                name,
                args,
                scope,
                index,
                target,
                borrowed_bytes_loans,
            );
        }
        #[cfg(test)]
        if self.operators_before_799 || self.recovery_legacy {
            return self.before_components_frame_resume_call_argument(
                expression,
                name,
                args,
                scope,
                index,
                target,
                borrowed_bytes_loans,
            );
        }
        let actual = self.values.pop().unwrap_or(None);
        let argument = &args[index];
        match &target {
            VerifierCallTarget::LiteralFormat => {
                if index > 0 {
                    if let Some(actual) = &actual {
                        reject_native_unit_value(self.program, argument, actual, self.diagnostics);
                        if !actual.native_unit
                            && !crate::literal_format::accepts_ast_type(&actual.ty)
                            && !self.recovery.explains_acceptance(
                                argument,
                                crate::literal_format::accepts_ast_type,
                            )
                        {
                            self.diagnostics.push(hints::text_values::format_value(
                                self.program,
                                self.types,
                                index - 1,
                                argument,
                                &actual.ty,
                            ));
                        }
                        let parameter = crate::ast::Param {
                            name: format!("value{}", index - 1),
                            mode: if actual.ty == Type::String {
                                ParamMode::Own
                            } else {
                                ParamMode::Value
                            },
                            ty: actual.ty.clone(),
                            span: argument.span,
                        };
                        check_argument_ownership(
                            self.program,
                            self.current.payload(),
                            name,
                            argument,
                            &parameter,
                            Some(actual),
                            &mut self.scopes[scope].bindings,
                            self.types,
                            self.allow_moves,
                            false,
                            false,
                            self.diagnostics,
                        );
                    }
                }
            }
            VerifierCallTarget::Native(import) => {
                if let (Some(actual), Some(parameter)) = (actual.as_ref(), import.params.get(index))
                {
                    reject_native_unit_value(self.program, argument, actual, self.diagnostics);
                    check_argument_ownership(
                        self.program,
                        self.current.payload(),
                        name,
                        argument,
                        parameter,
                        Some(actual),
                        &mut self.scopes[scope].bindings,
                        self.types,
                        self.allow_moves,
                        false,
                        false,
                        self.diagnostics,
                    );
                    if !actual.native_unit
                        && (actual.ty != parameter.ty
                            || (actual.mode != parameter.mode
                                && !(parameter.mode == ParamMode::Borrow
                                    && actual.mode == ParamMode::Own
                                    && matches!(&argument.kind, crate::ast::ExprKind::Var(_)))))
                    {
                        self.diagnostics.push(error(
                            self.program,
                            "SPX-B107",
                        "Native Rust Interop declaration set is unsupported: scalar value signature required",
                            argument.span,
                        ));
                    }
                }
            }
            VerifierCallTarget::Ordinary(specialized) => {
                let refused_parameter = specialized
                    .as_ref()
                    .and_then(VerifierFunctionSignature::source_function)
                    .is_some_and(|function| {
                        self.recovery
                            .callee_component_refusal(
                                function.payload(),
                                Some(index),
                                self.program,
                                self.types,
                                self.diagnostics,
                            )
                            .is_some()
                    });
                if let Some(param) = specialized
                    .as_ref()
                    .and_then(|target| target.params().get(index))
                {
                    if let Some(actual) = &actual {
                        reject_native_unit_value(self.program, argument, actual, self.diagnostics);
                    }
                    if let Some(actual) = actual.as_ref().filter(|actual| {
                        !refused_parameter
                            && !actual.native_unit
                            && actual.ty != param.ty
                            && !self.recovery.explains(argument, &param.ty)
                    }) {
                        let mut diagnostic = error(
                            self.program,
                            "SPX-T205",
                            format!(
                                "argument `{}` to `{name}` expects {}, received {}",
                                param.name,
                                type_name(self.program, self.types, &param.ty),
                                type_name(self.program, self.types, &actual.ty)
                            ),
                            argument.span,
                        );
                        if let Some(function) = specialized
                            .as_ref()
                            .and_then(VerifierFunctionSignature::source_function)
                        {
                            diagnostic =
                                diagnostic.with_related(parameter_site(function.payload(), index));
                        }
                        self.diagnostics.push(hints::with_optional_help(
                            diagnostic,
                            hints::argument_view_help(name, &param.ty, &actual.ty),
                        ));
                    }
                    check_argument_ownership(
                        self.program,
                        self.current.payload(),
                        name,
                        argument,
                        param,
                        actual.as_ref(),
                        &mut self.scopes[scope].bindings,
                        self.types,
                        self.allow_moves,
                        specialized
                            .as_ref()
                            .is_some_and(VerifierFunctionSignature::implicit_unique_ownership),
                        matches!(
                            specialized.as_ref(),
                            Some(VerifierFunctionSignature::Borrowed(function))
                                if function.payload().type_parameters.is_empty()
                        ),
                        self.diagnostics,
                    );
                }
            }
            VerifierCallTarget::Byte(op) => {
                if let Some(actual) = &actual {
                    reject_native_unit_value(self.program, argument, actual, self.diagnostics);
                    if !actual.native_unit
                        && !op.accepts_ast(index, &actual.ty)
                        && !self.recovery.explains_acceptance(argument, |declared| {
                            op.accepts_ast(index, declared)
                        })
                    {
                        self.diagnostics.push(hints::with_optional_help(
                            error(
                                self.program,
                                "SPX-T263",
                                format!(
                                    "byte operation `{name}` argument {index} has the wrong type"
                                ),
                                argument.span,
                            ),
                            hints::view_argument_help(name, &actual.ty),
                        ));
                    }
                }
            }
            VerifierCallTarget::HostIo(op) => {
                if let Some(actual) = &actual {
                    reject_native_unit_value(self.program, argument, actual, self.diagnostics);
                    if !actual.native_unit
                        && !op.accepts_ast(index, &actual.ty)
                        && !self.recovery.explains_acceptance(argument, |declared| {
                            op.accepts_ast(index, declared)
                        })
                    {
                        self.diagnostics.push(hints::with_optional_help(
                            error(
                                self.program,
                                "SPX-T269",
                                format!(
                                    "host I/O operation `{name}` argument {index} has the wrong type"
                                ),
                                argument.span,
                            ),
                            hints::view_argument_help(name, &actual.ty),
                        ));
                    }
                }
            }
            VerifierCallTarget::CommandIo(op) => {
                if crate::stdin_stream_ops::is_host(*op) {
                    if let Some(parameter) = crate::command_io_ops::ast_params(*op).get(index) {
                        check_argument_ownership(
                            self.program,
                            self.current.payload(),
                            name,
                            argument,
                            parameter,
                            actual.as_ref(),
                            &mut self.scopes[scope].bindings,
                            self.types,
                            self.allow_moves,
                            false,
                            false,
                            self.diagnostics,
                        );
                    }
                }
                if let Some(actual) = &actual {
                    reject_native_unit_value(self.program, argument, actual, self.diagnostics);
                    if !actual.native_unit
                        && !crate::command_io_ops::accepts_ast(*op, index, &actual.ty)
                        && !self.recovery.explains_acceptance(argument, |declared| {
                            crate::command_io_ops::accepts_ast(*op, index, declared)
                        })
                    {
                        self.diagnostics.push(error(
                            self.program,
                            "SPX-T270",
                            format!(
                                "command I/O operation `{name}` argument {index} has the wrong type"
                            ),
                            argument.span,
                        ));
                    }
                }
            }
        }
        let next = index + 1;
        let mut borrowed_bytes_loans = borrowed_bytes_loans;
        if next < args.len()
            && matches!(
                target,
                VerifierCallTarget::Byte(_)
                    | VerifierCallTarget::HostIo(_)
                    | VerifierCallTarget::CommandIo(_)
            )
        {
            // A byte or host operation has no parameter list that lends its
            // views.
            borrowed_bytes_loans.extend(crate::source_verify::loans::hold_argument_view(
                self.program,
                argument,
                actual.as_ref(),
                &mut self.scopes[scope].bindings,
                self.types,
            ));
        }
        if let Some(argument) = args.get(next) {
            self.frames.push(VerifierFrame::ResumeCallArgument {
                expression,
                name,
                args,
                scope,
                index: next,
                target,
                borrowed_bytes_loans,
            });
            self.frames.push(VerifierFrame::Enter {
                expression: argument,
                scope,
            });
        } else {
            release_borrowed_bytes_call_loans(
                &mut self.scopes[scope].bindings,
                &borrowed_bytes_loans,
            );
            let refused_return = match &target {
                VerifierCallTarget::Ordinary(Some(signature)) => {
                    signature.source_function().and_then(|function| {
                        self.recovery.callee_component_refusal(
                            function.payload(),
                            None,
                            self.program,
                            self.types,
                            self.diagnostics,
                        )
                    })
                }
                _ => None,
            };
            let output = match target {
                VerifierCallTarget::LiteralFormat => {
                    Some(CheckedValue::returned(Type::String, true))
                }
                VerifierCallTarget::Native(import) => {
                    let mut value = CheckedValue::returned(
                        import.result.value_type(),
                        import.result.is_owned(),
                    );
                    value.native_unit = import.result == ImportResult::Unit;
                    if import.result.is_borrowed() {
                        value.mode = ParamMode::Borrow;
                    }
                    Some(value)
                }
                VerifierCallTarget::Byte(op) => {
                    // A private partition returns a nominal owned Vec;
                    // scalar/view byte results remain non-owning.
                    let ty = op.ast_return_type();
                    let owns = self.types.needs_drop(&ty);
                    Some(CheckedValue::returned(ty, owns))
                }
                VerifierCallTarget::HostIo(op) => {
                    Some(CheckedValue::returned(op.ast_return_type(), false))
                }
                VerifierCallTarget::CommandIo(op) => Some(CheckedValue {
                    ty: crate::command_io_ops::ast_return_type(op),
                    mode: match op {
                        crate::hir::ResolvedHostCommandOperation::ArgUtf8 => ParamMode::Borrow,
                        crate::hir::ResolvedHostCommandOperation::StdinRead => ParamMode::Own,
                        crate::hir::ResolvedHostCommandOperation::ArgsLen
                        | crate::hir::ResolvedHostCommandOperation::StderrWrite
                        | crate::hir::ResolvedHostCommandOperation::StdoutAppend
                        | crate::hir::ResolvedHostCommandOperation::StderrAppend => {
                            ParamMode::Value
                        }
                        operation => match crate::command_io_ops::result_ownership(operation) {
                            crate::hir::OwnershipMode::Own => ParamMode::Own,
                            crate::hir::OwnershipMode::Borrow => ParamMode::Borrow,
                            _ => ParamMode::Value,
                        },
                    },
                    native_unit: false,
                }),
                VerifierCallTarget::Ordinary(Some(target)) => Some(CheckedValue::returned(
                    target.return_type().clone(),
                    self.types.needs_drop(target.return_type()),
                )),
                VerifierCallTarget::Ordinary(None) => None,
            };
            let output = output.map(|mut value| {
                if (name == crate::vec_field::NAME || name == crate::vec_ops::string_slot::NAME)
                    && matches!(value.ty, Type::Str | Type::SliceU8)
                {
                    value.mode = ParamMode::Borrow;
                }
                value
            });
            if let Some(origin) = refused_return {
                self.recovery.read_callee_refusal(origin);
                self.values.push(None);
            } else {
                self.values.push(output);
            }
        }
        Ok(())
    }

    pub(super) fn frame_resume_method_receiver(
        &mut self,
        expression: &'p Expr,
        receiver: &'p Expr,
        method: &'p str,
        args: &'p [Expr],
        scope: usize,
    ) -> Result<(), Diagnostic> {
        #[cfg(test)]
        if self.extended_before_799 {
            return self.before_extended_frame_resume_method_receiver(
                expression, receiver, method, args, scope,
            );
        }
        #[cfg(test)]
        if self.operators_before_799 || self.recovery_legacy {
            return self.before_components_frame_resume_method_receiver(
                expression, receiver, method, args, scope,
            );
        }
        let actual = self.values.pop().unwrap_or(None);
        let Some(receiver_value) = actual else {
            self.values.push(None);
            return Ok(());
        };
        let Type::Named {
            name: class_name,
            arguments: class_arguments,
        } = &receiver_value.ty
        else {
            self.diagnostics.push(hints::with_optional_help(
                error(
                    self.program,
                    "SPX-T203",
                    format!(
                        "method `{method}` requires a class receiver, found `{}`",
                        receiver_value.ty
                    ),
                    receiver.span,
                ),
                hints::method_receiver_help(&receiver_value.ty, method),
            ));
            self.values.push(None);
            return Ok(());
        };
        if !class_arguments.is_empty() {
            let vector = class_name == "Vec";
            self.diagnostics.push(hints::with_optional_help(
                error(
                    self.program,
                    "SPX-T203",
                    format!(
                        "method `{method}` on generic class `{class_name}` is not supported in this slice"
                    ),
                    expression.span,
                ),
                hints::method_receiver_help(&receiver_value.ty, method).filter(|_| vector),
            ));
            self.values.push(None);
            return Ok(());
        }
        let declaration = self.types.declaration(class_name);
        let _ = declaration;
        // Class Inheritance v1: resolution walks the receiver's
        // ancestor chain nearest-first; an inherited method's
        // declared class owns the expected `self` type.
        let Some((holder_name, method_fn)) = resolve_class_method(self.types, class_name, method)
        else {
            self.diagnostics.push(hints::with_optional_help(
                error(
                    self.program,
                    "SPX-T203",
                    format!("unknown method `{method}` on `{class_name}`"),
                    expression.span,
                ),
                hints::members::method(self.types, class_name, method, args.len()),
            ));
            self.values.push(None);
            return Ok(());
        };
        let Some(self_param) = method_fn.params.first() else {
            self.diagnostics.push(error(
                self.program,
                "SPX-T205",
                format!("method `{method}` on `{class_name}` has no `self` parameter"),
                method_fn.span,
            ));
            self.values.push(None);
            return Ok(());
        };
        let expected_self = Type::Named {
            name: holder_name.to_owned(),
            arguments: Vec::new(),
        };
        if self_param.mode != ParamMode::Value || self_param.ty != expected_self {
            self.diagnostics.push(error(
                self.program,
                "SPX-T205",
                format!(
                    "method `{method}` expects a value-mode `self: {holder_name}` receiver, found `{}`",
                    self_param.ty
                ),
                self_param.span,
            ));
            self.values.push(None);
            return Ok(());
        }
        if method_fn.params.len() - 1 != args.len() {
            self.diagnostics.push(error(
                self.program,
                "SPX-T204",
                format!(
                    "`{}.{}` expects {} arguments, received {}",
                    class_name,
                    method,
                    method_fn.params.len() - 1,
                    args.len()
                ),
                expression.span,
            ));
            self.values.push(None);
            return Ok(());
        }
        check_argument_ownership(
            self.program,
            self.current.payload(),
            method_fn.name.as_str(),
            receiver,
            self_param,
            Some(&receiver_value),
            &mut self.scopes[scope].bindings,
            self.types,
            self.allow_moves,
            true,
            false,
            self.diagnostics,
        );
        if args.is_empty() {
            if let Some(origin) = self.recovery.callee_component_refusal(
                method_fn,
                None,
                self.program,
                self.types,
                self.diagnostics,
            ) {
                self.recovery.read_callee_refusal(origin);
                self.values.push(None);
                return Ok(());
            }
            self.values.push(Some(CheckedValue::returned(
                method_fn.return_type.clone(),
                self.types.needs_drop(&method_fn.return_type),
            )));
            return Ok(());
        }
        self.frames.push(VerifierFrame::ResumeMethodArgument {
            expression,
            method: method_fn,
            args,
            scope,
            index: 0,
        });
        self.frames.push(VerifierFrame::Enter {
            expression: &args[0],
            scope,
        });
        Ok(())
    }

    pub(super) fn frame_resume_method_argument(
        &mut self,
        expression: &'p Expr,
        method: &'p Function,
        args: &'p [Expr],
        scope: usize,
        index: usize,
    ) -> Result<(), Diagnostic> {
        #[cfg(test)]
        if self.extended_before_799 {
            return self.before_extended_frame_resume_method_argument(
                expression, method, args, scope, index,
            );
        }
        #[cfg(test)]
        if self.operators_before_799 || self.recovery_legacy {
            return self.before_components_frame_resume_method_argument(
                expression, method, args, scope, index,
            );
        }
        let actual = self.values.pop().unwrap_or(None);
        let argument = &args[index];
        if let Some(param) = method.params.get(index + 1) {
            let refused_parameter = self
                .recovery
                .callee_component_refusal(
                    method,
                    Some(index + 1),
                    self.program,
                    self.types,
                    self.diagnostics,
                )
                .is_some();
            if let Some(actual) = &actual {
                reject_native_unit_value(self.program, argument, actual, self.diagnostics);
            }
            if actual.as_ref().is_some_and(|actual| {
                !refused_parameter
                    && !actual.native_unit
                    && actual.ty != param.ty
                    && !self.recovery.explains(argument, &param.ty)
            }) {
                let diagnostic = error(
                    self.program,
                    "SPX-T205",
                    format!(
                        "argument `{}` to `{}` expects {}, received {}",
                        param.name,
                        method.name,
                        param.ty,
                        actual.as_ref().expect("type checked above").ty
                    ),
                    argument.span,
                );
                self.diagnostics.push(hints::with_optional_help(
                    diagnostic.with_related(parameter_site(method, index + 1)),
                    actual.as_ref().and_then(|actual| {
                        hints::text_values::copy_help(&param.ty, &actual.ty, argument)
                    }),
                ));
            }
            check_argument_ownership(
                self.program,
                self.current.payload(),
                method.name.as_str(),
                argument,
                param,
                actual.as_ref(),
                &mut self.scopes[scope].bindings,
                self.types,
                self.allow_moves,
                true,
                false,
                self.diagnostics,
            );
        }
        let next = index + 1;
        if let Some(argument) = args.get(next) {
            self.frames.push(VerifierFrame::ResumeMethodArgument {
                expression,
                method,
                args,
                scope,
                index: next,
            });
            self.frames.push(VerifierFrame::Enter {
                expression: argument,
                scope,
            });
        } else if let Some(origin) = self.recovery.callee_component_refusal(
            method,
            None,
            self.program,
            self.types,
            self.diagnostics,
        ) {
            self.recovery.read_callee_refusal(origin);
            self.values.push(None);
        } else {
            self.values.push(Some(CheckedValue::returned(
                method.return_type.clone(),
                self.types.needs_drop(&method.return_type),
            )));
        }
        Ok(())
    }

    pub(super) fn frame_resume_try(
        &mut self,
        expression: &'p Expr,
        operand: &'p Expr,
        scope: usize,
    ) -> Result<(), Diagnostic> {
        #[cfg(test)]
        if self.extended_before_799 {
            return self.before_extended_frame_resume_try(expression, operand, scope);
        }
        #[cfg(test)]
        if self.operators_before_799 || self.recovery_legacy {
            return self.before_components_frame_resume_try(expression, operand, scope);
        }
        let Some(operand_value) = self.values.pop().flatten() else {
            self.values.push(None);
            return Ok(());
        };
        reject_native_unit_value(self.program, operand, &operand_value, self.diagnostics);
        if !self.allow_moves {
            self.diagnostics.push(error(
                self.program,
                "SPX-T218",
                "`?` is only valid in an executable function body",
                expression.span,
            ));
        }
        let exact_owned_result = crate::source_verify::declared_type::generic_result::concrete_try(
            &operand_value.ty,
            &self.current.payload().return_type,
        );
        if exact_owned_result && self.allow_moves {
            mark_value_sources_moved(
                self.program,
                operand,
                &mut self.scopes[scope].bindings,
                self.types,
                self.diagnostics,
            );
        }
        if self.scopes[scope].bindings.values().any(|binding| {
            binding.availability != Availability::Moved && self.types.needs_drop(&binding.ty)
        }) {
            self.diagnostics.push(
                error(
                    self.program,
                    "SPX-T218",
                    "`?` with a live resource binding is not supported yet",
                    expression.span,
                )
                .with_help(hints::LIVE_OWNER_TRY_HELP),
            );
        }
        if let Some((ok, error_ty)) = ordinary_result_arguments(&operand_value.ty) {
            let Some((_residual_ok_ty, residual_error_ty)) =
                ordinary_result_arguments(&self.current.payload().return_type)
            else {
                self.diagnostics.push(error(
                    self.program,
                    "SPX-T218",
                    format!(
                        "function `{}` must return the ordinary compiler-owned Result to propagate a Result with `?`",
                        self.current.name()
                    ),
                    expression.span,
                ).with_help(crate::source_verify::hints::TRY_RESULT_RETURN_HELP));
                self.values.push(Some(CheckedValue::value(ok.clone())));
                return Ok(());
            };
            if error_ty != residual_error_ty {
                self.diagnostics.push(error(
                    self.program,
                    "SPX-T219",
                    format!("`?` cannot propagate error type {error_ty} into Result error type {residual_error_ty}"),
                    expression.span,
                ));
            }
            let exact_owned = exact_owned_result;
            if !exact_owned
                && (!crate::source_verify::is_scalar_source_type(ok)
                    || !crate::source_verify::is_scalar_source_type(error_ty)
                    || !crate::source_verify::is_scalar_source_type(residual_error_ty))
            {
                self.diagnostics.push(error(
                    self.program,
                    "SPX-T218",
                    "Result `?` accepts only direct Copy scalar success and error payloads",
                    expression.span,
                ));
            }
            self.values.push(Some(CheckedValue::value(ok.clone())));
            return Ok(());
        }
        if let Some(some) = ordinary_option_argument(&operand_value.ty) {
            let outer = ordinary_option_argument(&self.current.payload().return_type);
            if outer.is_none() {
                self.diagnostics.push(error(
                    self.program,
                    "SPX-T218",
                    format!("function `{}` must return the ordinary compiler-owned Option to propagate an Option with `?`", self.current.name()),
                    expression.span,
                ));
            } else if !crate::source_verify::is_scalar_source_type(some)
                || outer.is_some_and(|value| !crate::source_verify::is_scalar_source_type(value))
            {
                self.diagnostics.push(error(
                    self.program,
                    "SPX-T218",
                    "Option `?` accepts only direct Copy scalar source and enclosing payloads",
                    expression.span,
                ));
            }
            self.values.push(Some(CheckedValue::value(some.clone())));
            return Ok(());
        }
        self.diagnostics.push(error(
            self.program,
            "SPX-T218",
            format!(
                "`?` operand must be an ordinary compiler-owned Result or Option, received {}",
                type_name(self.program, self.types, &operand_value.ty)
            ),
            expression.span,
        ));
        self.values.push(None);
        Ok(())
    }

    /// Resumable Effects v1 (issue #204): the request's own verified value
    /// is discarded (its type was already checked against the declared
    /// request type by `hir::resolve_yield`); the whole `yield` expression
    /// verifies as the enclosing function's declared response type. Falls
    /// back to `None` (unverified) rather than a wrong or asserted type if
    /// this function turns out not to declare `yields` at all -- a case
    /// `parser::yields`/`hir::resolve_yield` already refuse, so this is
    /// defensive only.
    pub(super) fn frame_resume_yield(
        &mut self,
        _expression: &'p Expr,
        _request: &'p Expr,
    ) -> Result<(), Diagnostic> {
        #[cfg(test)]
        if self.extended_before_799 {
            return self.before_extended_frame_resume_yield(_expression, _request);
        }
        #[cfg(test)]
        if self.operators_before_799 || self.recovery_legacy {
            return self.before_components_frame_resume_yield(_expression, _request);
        }
        self.values.pop();
        let value = self
            .current
            .yields()
            .as_ref()
            .map(|yields| CheckedValue::value(yields.response_type.clone()));
        self.values.push(value);
        Ok(())
    }

    pub(super) fn frame_resume_project(
        &mut self,
        expression: &'p Expr,
        base: &'p Expr,
        field: &'p str,
    ) -> Result<(), Diagnostic> {
        #[cfg(test)]
        if self.extended_before_799 {
            return self.before_extended_frame_resume_project(expression, base, field);
        }
        #[cfg(test)]
        if self.operators_before_799 || self.recovery_legacy {
            return self.before_components_frame_resume_project(expression, base, field);
        }
        let Some(base_value) = self.values.pop().flatten() else {
            self.values.push(None);
            return Ok(());
        };
        reject_native_unit_value(self.program, base, &base_value, self.diagnostics);
        if self.loop_depth != 0
            && !crate::source_verify::declared_type::copy_record_collection::loop_projection_admitted(
                self.types,
                &base_value.ty,
            )
        {
            self.diagnostics.push(error(
                self.program,
                "SPX-T252",
                "record field projection is not yet admitted in while bodies",
                expression.span,
            ));
        }
        let Some(fields) = effective_record_fields(self.types, &base_value.ty) else {
            self.diagnostics.push(error(
                self.program,
                "SPX-T214",
                format!("cannot project field `{field}` from `{}`", base_value.ty),
                expression.span,
            ));
            self.values.push(None);
            return Ok(());
        };
        let Some(declared) = fields.iter().find(|candidate| candidate.name == field) else {
            self.diagnostics
                .push(crate::source_verify::hints::members::field(
                    error(
                        self.program,
                        "SPX-T214",
                        format!("record `{}` has no field `{field}`", base_value.ty),
                        expression.span,
                    ),
                    field,
                    Some(fields),
                    std::iter::empty(),
                ));
            self.values.push(None);
            return Ok(());
        };
        let field_refusal = match &base_value.ty {
            Type::Named { name, .. } => self.recovery.declared_field_refusal(
                name,
                declared,
                self.program,
                self.types,
                self.diagnostics,
            ),
            _ => None,
        };
        if let Some(origin) = field_refusal {
            self.recovery.read_callee_refusal(origin);
            self.values.push(None);
            return Ok(());
        }
        let projected = self
            .types
            .record_field_type(&base_value.ty, declared)
            .unwrap_or_else(|| declared.ty.clone());
        if let Some(refusal) = sealed_outcome::read_refusal(
            self.program,
            self.types,
            None,
            (base, &base_value.ty),
            (field, &projected),
            expression.span,
        ) {
            self.diagnostics.push(refusal);
            self.values.push(None);
            return Ok(());
        }
        let mode = if self.types.needs_drop(&projected) {
            base_value.mode
        } else {
            ParamMode::Value
        };
        self.values.push(Some(CheckedValue {
            ty: projected,
            mode,
            native_unit: false,
        }));
        Ok(())
    }
}

impl<'a, 'v, 'p> IterativeVerifier<'a, 'v, 'p> {
    pub(super) fn refused_callee_return(&mut self, target: &VerifierCallTarget<'p>) -> bool {
        #[cfg(test)]
        if self.extended_before_799 {
            return self.before_extended_refused_callee_return(target);
        }
        let origin = match target {
            VerifierCallTarget::Ordinary(Some(signature)) => {
                signature.source_function().and_then(|function| {
                    self.recovery.callee_component_refusal(
                        function.payload(),
                        None,
                        self.program,
                        self.types,
                        self.diagnostics,
                    )
                })
            }
            _ => None,
        };
        if let Some(origin) = origin {
            self.recovery.read_callee_refusal(origin);
            true
        } else {
            false
        }
    }
}

impl IterativeVerifier<'_, '_, '_> {
    /// The type arguments that a call omits, from the types of its arguments. The
    /// scan of a loop body reads the signature only, so the inferred vector is
    /// held to the loop rule here.
    pub(super) fn omitted_type_arguments(
        &mut self,
        target: &FunctionRef<'_>,
        call: &Expr,
        scope: usize,
    ) -> Option<Vec<Type>> {
        let span = call.span;
        let inferred = crate::source_verify::generic_inference::arguments_for_call(
            self.program,
            self.current,
            target,
            call,
            &self.scopes[scope].bindings,
            self.functions,
            self.types,
        )?;
        if self.loop_depth != 0
            && !crate::loop_calls::ast_generic_call_admitted(target.payload(), &inferred)
        {
            self.diagnostics.push(error(
                self.program,
                "SPX-T252",
                "generic calls are not yet admitted in while bodies",
                span,
            ));
        }
        Some(inferred)
    }

    /// [`Self::publish_source_place`] for `row.field`: an owning `Option` or
    /// `Result` in a field leaves the record by `match own` only.
    pub(super) fn publish_projected_place(
        &mut self,
        expression: &Expr,
        place: crate::source_verify::place::SourcePlace,
        scope: usize,
    ) {
        let owned = sealed_outcome::sealed(&place.ty).then(|| place.ty.clone());
        self.publish_source_place(place, scope);
        let (Some(owned), Some(Some(_)), ExprKind::Project { base, field, .. }) =
            (owned, self.values.last(), &expression.kind)
        else {
            return;
        };
        let bindings = &self.scopes[scope].bindings;
        let Some(record) = source_place(base, bindings, self.types) else {
            return;
        };
        if let Some(refusal) = sealed_outcome::read_refusal(
            self.program,
            self.types,
            Some(bindings),
            (&**base, &record.ty),
            (field.as_str(), &owned),
            expression.span,
        ) {
            self.diagnostics.push(refusal);
            self.values.pop();
            self.values.push(None);
        }
    }

    // Availability and partial-move diagnostics have already run on the exact
    // complete place. Never bypass them when withdrawing a raw field type.
    pub(super) fn publish_source_place(
        &mut self,
        place: crate::source_verify::place::SourcePlace,
        scope: usize,
    ) {
        if let Some(origin) = self.recovery.source_place_refusal(
            &place,
            &self.scopes[scope].bindings,
            self.program,
            self.types,
            self.diagnostics,
        ) {
            self.recovery.read_callee_refusal(origin);
            self.values.push(None);
        } else {
            self.values.push(Some(CheckedValue {
                ty: place.ty,
                mode: place.mode,
                native_unit: false,
            }));
        }
    }
}
