//! Complete expression projection shared by additive graph schemas.
use super::*;

pub(super) fn expr_json(
    program: &ResolvedProgram,
    expression: &ResolvedExpr,
) -> Result<String, Diagnostic> {
    // Explicit matches already use ownership_mode for the scrutinee. Keep
    // that wire meaning and distinguish the ownership of the result.
    let result_key = match &expression.kind {
        ResolvedExprKind::Match {
            mode: ResolvedMatchMode::Own | ResolvedMatchMode::Borrow,
            ..
        } => "result_ownership_mode",
        _ => "ownership_mode",
    };
    let header = format!(
        "\"id\":{},\"type_id\":{},\"{result_key}\":{}",
        quote_json(expression.id.as_str()),
        quote_json(&expression.ty.identity_key()),
        quote_json(ownership_text(expression.ownership))
    );
    let output = match &expression.kind {
        ResolvedExprKind::LexicalExit { kind, target, value } => lexical_exit::expression_json(program, &header, kind, target, value.as_deref())?,
        ResolvedExprKind::Closure {..} | ResolvedExprKind::FunctionReference {..} | ResolvedExprKind::Invoke {..} => function_values::expression_json(program,expression,&header)?,
        ResolvedExprKind::Int(value) => {
            format!(
                "{{{header},\"kind\":\"int\",\"value\":{}}}",
                quote_json(&value.to_string())
            )
        }
        ResolvedExprKind::Int32(value) => {
            format!("{{{header},\"kind\":\"int32\",\"value\":{value}}}")
        }
        ResolvedExprKind::Char(value) => format!(
            "{{{header},\"kind\":\"char\",\"value\":{value},\"display\":{}}}",
            quote_json(&crate::format::canonical_char(*value))
        ),
        ResolvedExprKind::Uint32(value) => {
            format!("{{{header},\"kind\":\"uint32\",\"value\":{value}}}")
        }
        ResolvedExprKind::Uint8(value) => {
            format!("{{{header},\"kind\":\"uint8\",\"value\":{value}}}")
        }
        ResolvedExprKind::Usize(value) => format!(
            "{{{header},\"kind\":\"usize\",\"value\":{}}}",
            quote_json(&value.to_string())
        ),
        ResolvedExprKind::ArrayU8(values) => format!(
            "{{{header},\"kind\":\"array_u8\",\"form\":\"explicit\",\"length\":{},\"values\":[{}]}}",
            values.len(),
            values.iter().map(u8::to_string).collect::<Vec<_>>().budgeted_join(",")
        ),
        ResolvedExprKind::RepeatArrayU8 { value, count } => format!(
            "{{{header},\"kind\":\"array_u8\",\"form\":\"repeat\",\"length\":{count},\"value\":{value}}}"
        ),
        ResolvedExprKind::Float32(bits) => format!(
            "{{{header},\"kind\":\"float32\",\"bits\":\"{bits:08x}\",\"value\":{}}}",
            quote_json(&crate::format::canonical_f32_bits(*bits))
        ),
        ResolvedExprKind::Float64(bits) => format!(
            "{{{header},\"kind\":\"float64\",\"bits\":\"{bits:016x}\",\"value\":{}}}",
            quote_json(&crate::format::canonical_f64_bits(*bits))
        ),
        ResolvedExprKind::Bool(value) => {
            format!("{{{header},\"kind\":\"bool\",\"value\":{value}}}")
        }
        ResolvedExprKind::BorrowedUtf8Literal(value) => format!(
            "{{{header},\"kind\":\"borrowed_utf8_literal\",\"root_kind\":\"source_expr_static\",\"byte_length\":{},\"value\":{},\"display\":{}}}",
            value.len(), quote_json(value), quote_json(&crate::format::canonical_borrowed_utf8_literal(value))
        ),
        ResolvedExprKind::String(value) => format!(
            "{{{header},\"kind\":\"string\",\"value\":{},\"display\":{}}}",
            quote_json(value),
            quote_json(&crate::format::canonical_string(value))
        ),
        ResolvedExprKind::Place(place) => format!(
            "{{{header},\"kind\":\"place\",\"place\":{}}}",
            place_json(place)
        ),
        ResolvedExprKind::BorrowPlace { operation, place } => format!(
            "{{{header},\"kind\":\"byte_view\",\"operation\":{},\"place\":{}}}",
            quote_json(operation.as_str()),
            place_json(place)
        ),
        ResolvedExprKind::ByteRange { operation, source, start, end } => format!(
            "{{{header},\"kind\":\"byte_range\",\"operation\":{},\"source\":{},\"start\":{},\"end\":{},\"status_domain\":{},\"status_codes\":{{\"start_after_end\":{},\"end_out_of_bounds\":{}}}}}",
            quote_json(operation.as_str()), expr_json(program, source)?,
            expr_json(program, start)?, expr_json(program, end)?,
            quote_json(crate::byte_ops::RANGE_STATUS_DOMAIN),
            crate::byte_ops::RANGE_START_AFTER_END_CODE,
            crate::byte_ops::RANGE_END_OUT_OF_BOUNDS_CODE,
        ),
        ResolvedExprKind::RowLoan { loan, args } => {
            super::row_loan::expression_json(program, &header, loan, args)?
        }
        ResolvedExprKind::VecFieldRead { origin, element, field, bytes, args } => {
            let arguments = args.iter().map(|arg| expr_json(program, arg))
                .collect::<Result<Vec<_>, _>>()?.budgeted_join(",");
            format!("{{{header},\"kind\":\"vec_field_read\",\"element_type\":{},\"field\":{},\"bytes\":{bytes},\"source_form\":{},\"args\":[{arguments}]}}",
                type_json(element), quote_json(field.as_str()), quote_json(origin.as_str()))
        }
        ResolvedExprKind::Call {
            callee,
            type_arguments,
            instance,
            args,
        } => {
            let args = args
                .iter()
                .map(|argument| expr_json(program, argument))
                .collect::<Result<Vec<_>, _>>()?
                .budgeted_join(",");
            if let Some(instance) = instance {
                format!(
                    "{{{header},\"kind\":\"call_instance\",\"template\":{},\"instance\":{},\"type_arguments\":[{}],\"args\":[{}]}}",
                    quote_json(callee.as_str()),
                    quote_json(instance.as_str()),
                    type_arguments.iter().map(type_json).collect::<Vec<_>>().budgeted_join(","),
                    args
                )
            } else {
                format!(
                    "{{{header},\"kind\":\"call\",\"callee\":{},\"args\":[{}]}}",
                    quote_json(callee.as_str()),
                    args
                )
            }
        }
        ResolvedExprKind::LiteralFormat { template, args } => {
            let args = args.iter().map(|argument| expr_json(program, argument))
                .collect::<Result<Vec<_>, _>>()?.budgeted_join(",");
            format!(
                "{{{header},\"kind\":\"literal_format\",\"template\":{},\"args\":[{}]}}",
                quote_json(template), args
            )
        }
        ResolvedExprKind::NativeRustImportCall(call) => {
            let args = call
                .args
                .iter()
                .map(|argument| expr_json(program, argument))
                .collect::<Result<Vec<_>, _>>()?
                .budgeted_join(",");
            format!(
                "{{{header},\"kind\":\"native_rust_import_call\",\"import\":{},\"result\":{}{},\"args\":[{}]}}",
                quote_json(call.import.as_str()),
                quote_json(native_import::result_text(&call.result)),
                native_import::view_relation(&call.result),
                args
            )
        }
        ResolvedExprKind::HostCommandCall(call) => {
            let args = call
                .args
                .iter()
                .map(|argument| expr_json(program, argument))
                .collect::<Result<Vec<_>, _>>()?
                .budgeted_join(",");
            format!(
                "{{{header},\"kind\":\"host_command_call\",\"operation\":{},\"args\":[{}]}}",
                quote_json(crate::command_io_ops::id(call.operation)),
                args
            )
        }
        ResolvedExprKind::Unary { op, value } => format!(
            "{{{header},\"kind\":\"unary\",\"op\":{},\"value\":{}}}",
            quote_json(unary_text(*op)),
            expr_json(program, value)?
        ),
        ResolvedExprKind::Binary { op, left, right } => format!(
            "{{{header},\"kind\":\"binary\",\"op\":{},\"left\":{},\"right\":{}}}",
            quote_json(binary_text(*op)),
            expr_json(program, left)?,
            expr_json(program, right)?
        ),
        ResolvedExprKind::VecConstructor { element, count, statements, tail } => {
            crate::hir::vec_constructor::authenticate(expression)?;
            format!("{{{header},\"kind\":\"vec_constructor\",\"element\":{},\"count\":{count},\"statements\":[{}],\"tail\":{}}}",
                type_json(element), statements.iter().map(|statement| statement_json(program, statement)).collect::<Result<Vec<_>, _>>()?.budgeted_join(","), expr_json(program, tail)?)
        }
        ResolvedExprKind::Block { statements, tail } => format!(
            "{{{header},\"kind\":\"block\",\"statements\":[{}],\"tail\":{}}}",
            statements
                .iter()
                .map(|statement| statement_json(program, statement))
                .collect::<Result<Vec<_>, _>>()?
                .budgeted_join(","),
            expr_json(program, tail)?
        ),
        ResolvedExprKind::If {
            condition,
            then_branch,
            else_branch,
        } => format!(
            "{{{header},\"kind\":\"if\",\"condition\":{},\"then\":{},\"else\":{}}}",
            expr_json(program, condition)?,
            expr_json(program, then_branch)?,
            expr_json(program, else_branch)?
        ),
        ResolvedExprKind::ConstructRecord { record, fields } => {
            let instance = match &expression.ty {
                ResolvedType::Nominal { arguments, .. } if !arguments.is_empty() => {
                    format!(",\"record_type\":{}", type_json(&expression.ty))
                }
                _ => String::new(),
            };
            format!(
                "{{{header},\"kind\":\"construct_record\",\"record\":{}{instance},\"fields\":[{}]}}",
                quote_json(record.as_str()),
                fields
                    .iter()
                    .map(|initializer| {
                        Ok(format!(
                            "{{\"field\":{},\"value\":{}}}",
                            quote_json(initializer.field.as_str()),
                            expr_json(program, &initializer.value)?
                        ))
                    })
                    .collect::<Result<Vec<_>, Diagnostic>>()?
                    .budgeted_join(",")
            )
        }
        ResolvedExprKind::ConstructVariant {
            variant,
            case,
            fields,
        } => format!(
            "{{{header},\"kind\":\"construct_variant\",\"variant\":{},\"case\":{},\"fields\":[{}]}}",
            quote_json(variant.as_str()),
            quote_json(case.as_str()),
            fields
                .iter()
                .map(|initializer| {
                    Ok(format!(
                        "{{\"field\":{},\"value\":{}}}",
                        quote_json(initializer.field.as_str()),
                        expr_json(program, &initializer.value)?
                    ))
                })
                .collect::<Result<Vec<_>, Diagnostic>>()?
                .budgeted_join(",")
        ),
        ResolvedExprKind::Match {
            mode,
            scrutinee,
            arms,
        } => {
            // Refutable Match v1: matches carrying guards or literal/or
            // patterns project `"exhaustive":false` plus additive per-arm
            // guard nodes; every pre-feature match keeps the exact
            // `"exhaustive":true` bytes. A borrowed byte traversal receiver
            // selects only `Some`; its `None` is the backend invariant refusal.
            let exhaustive = !crate::hir::is_partial_byte_receiver(expression)
                && !arms.iter().any(|arm| {
                arm.guard.is_some()
                    || matches!(
                        &arm.pattern,
                        crate::hir::ResolvedMatchPattern::Literal(_)
                            | crate::hir::ResolvedMatchPattern::Or(_)
                            | crate::hir::ResolvedMatchPattern::Binding(_)
                    )
            });
            format!(
                "{{{header},\"kind\":\"match\"{},\"exhaustive\":{exhaustive},\"scrutinee\":{},\"arms\":[{}]}}",
                explicit_match_mode_json(*mode),
                expr_json(program, scrutinee)?,
                arms.iter()
                    .enumerate()
                    .map(|(index, arm)| {
                        let arm_id = format!("{}:match-arm:{index}", expression.id.as_str());
                        let pattern_id = format!("{arm_id}:pattern");
                        let guard = match &arm.guard {
                            Some(guard) => {
                                let guard_id = format!("{arm_id}:guard");
                                format!(
                                    ",\"guard\":{{\"id\":{},\"kind\":\"guard\",\"condition\":{}}}",
                                    quote_json(&guard_id),
                                    expr_json(program, guard)?
                                )
                            }
                            None => String::new(),
                        };
                        Ok(format!(
                            "{{\"id\":{},\"kind\":\"match_arm\",\"pattern\":{},\"value\":{}{guard}}}",
                            quote_json(&arm_id),
                            graph_match_pattern_json(&arm.pattern, &pattern_id),
                            expr_json(program, &arm.value)?
                        ))
                    })
                    .collect::<Result<Vec<_>, Diagnostic>>()?
                    .budgeted_join(",")
            )
        }
        ResolvedExprKind::Try {
            operand,
            result,
            ok_case,
            ok_field,
            err_case,
            err_field,
            residual_type,
        } => format!(
            "{{{header},\"kind\":\"try_result\",\"evaluation\":\"once\",\"operand\":{},\"source_result_type_id\":{},\"source_result_type\":{},\"residual_result_type_id\":{},\"residual_result_type\":{},\"result\":{},\"ok_case\":{},\"ok_field\":{},\"err_case\":{},\"err_field\":{},\"err_exit\":\"normal_result\",\"epilogue\":\"shared_postconditions\"}}",
            expr_json(program, operand)?,
            quote_json(&operand.ty.identity_key()),
            type_json(&operand.ty),
            quote_json(&residual_type.identity_key()),
            type_json(residual_type),
            quote_json(result.as_str()),
            quote_json(ok_case.as_str()),
            quote_json(ok_field.as_str()),
            quote_json(err_case.as_str()),
            quote_json(err_field.as_str())
        ),
        ResolvedExprKind::TryOption {
            operand,
            option,
            some_case,
            some_field,
            none_case,
            residual_type,
        } => format!(
            "{{{header},\"kind\":\"try_option\",\"evaluation\":\"once\",\"operand\":{},\"source_option_type_id\":{},\"source_option_type\":{},\"residual_option_type_id\":{},\"residual_option_type\":{},\"option\":{},\"some_case\":{},\"some_field\":{},\"none_case\":{},\"none_exit\":\"normal_result\",\"epilogue\":\"shared_postconditions\"}}",
            expr_json(program, operand)?,
            quote_json(&operand.ty.identity_key()),
            type_json(&operand.ty),
            quote_json(&residual_type.identity_key()),
            type_json(residual_type),
            quote_json(option.as_str()),
            quote_json(some_case.as_str()),
            quote_json(some_field.as_str()),
            quote_json(none_case.as_str())
        ),
        ResolvedExprKind::UpdateRecord {
            base,
            record,
            fields,
        } => format!(
            "{{{header},\"kind\":\"update_record\",\"base\":{},\"record\":{},\"fields\":[{}]}}",
            expr_json(program, base)?,
            quote_json(record.as_str()),
            fields
                .iter()
                .map(|initializer| {
                    Ok(format!(
                        "{{\"field\":{},\"value\":{}}}",
                        quote_json(initializer.field.as_str()),
                        expr_json(program, &initializer.value)?
                    ))
                })
                .collect::<Result<Vec<_>, Diagnostic>>()?
                .budgeted_join(",")
        ),
        ResolvedExprKind::Project { base, field } => format!(
            "{{{header},\"kind\":\"project\",\"base\":{},\"field\":{}}}",
            expr_json(program, base)?,
            quote_json(field.as_str())
        ),
        ResolvedExprKind::Upcast { source } => format!(
            "{{{header},\"kind\":\"upcast\",\"source\":{}}}",
            expr_json(program, source)?
        ),
        // Resumable Effects v1 (issue #204): the request's own type is the
        // enclosing function's declared `yields` request type; this node's
        // own `type_id`/`ownership_mode` (in `header`) already carry the
        // declared response type, so only the request needs restating here.
        // See `docs/RESUMABLE-EFFECTS-V1.md`.
        ResolvedExprKind::Yield { request } => format!(
            "{{{header},\"kind\":\"yield\",\"request\":{},\"request_type_id\":{},\"request_type\":{}}}",
            expr_json(program, request)?,
            quote_json(&request.ty.identity_key()),
            type_json(&request.ty)
        ),
    };
    Ok(output)
}

fn statement_json(
    program: &ResolvedProgram,
    statement: &ResolvedStatement,
) -> Result<String, Diagnostic> {
    match statement {
        ResolvedStatement::CopyDiscard { value, .. } => Ok(format!(
            "{{\"kind\":\"copy_discard\",\"value\":{}}}",
            expr_json(program, value)?
        )),
        ResolvedStatement::Let {
            binding,
            mutable,
            value,
            ..
        } => {
            // The mutable flag is additive and emitted only for `let mut`
            // bindings so pre-mutation graphs stay byte-identical.
            let mutable_field = if *mutable { ",\"mutable\":true" } else { "" };
            Ok(format!(
                "{{\"kind\":\"let\",\"binding\":{{\"id\":{},\"name\":{},\"type_id\":{},\"ownership_mode\":{}}}{},\"value\":{}}}",
                quote_json(binding.id.as_str()),
                quote_json(&binding.name),
                quote_json(&binding.ty.identity_key()),
                quote_json(ownership_text(binding.ownership)),
                mutable_field,
                expr_json(program, value)?
            ))
        }
        ResolvedStatement::Assign {
            binding,
            field,
            value,
            ..
        } => {
            // The field attribute is additive and emitted only on
            // `<binding>.<field>` targets so pre-field-mutation graphs stay
            // byte-identical.
            let field_attribute = match field {
                Some(field) => format!(",\"field\":{}", quote_json(field.as_str())),
                None => String::new(),
            };
            Ok(format!(
                "{{\"kind\":\"assign\",\"target\":{{\"id\":{},\"name\":{},\"type_id\":{},\"ownership_mode\":{}}},\"value\":{}{field_attribute}}}",
                quote_json(binding.id.as_str()),
                quote_json(&binding.name),
                quote_json(&binding.ty.identity_key()),
                quote_json(ownership_text(binding.ownership)),
                expr_json(program, value)?
            ))
        }
        ResolvedStatement::Unsafe { audit, body, .. } => Ok(format!(
            "{{\"kind\":\"unsafe\",\"audit\":{},\"body\":{}}}",
            quote_json(audit),
            expr_json(program, body)?
        )),
        ResolvedStatement::LexicalWhile {
            condition,
            body,
            latch,
            ..
        } => lexical_exit::statement_json(program, condition, body, latch),
        ResolvedStatement::While {
            condition, body, ..
        } => Ok(format!(
            "{{\"kind\":\"while\",\"condition\":{},\"body\":{}}}",
            expr_json(program, condition)?,
            expr_json(program, body)?
        )),
    }
}
