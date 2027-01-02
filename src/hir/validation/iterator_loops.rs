use super::*;
mod field_scope;

impl HirValidator<'_> {
    /// Bounded While-Loops v1 plus Indexed Byte Loop v2 admission re-check at
    /// the HIR trust boundary. Loop conditions and bodies admit Copy-scalar
    /// operations plus exact read-only `byte_len`/`byte_get` and one direct
    /// guard-free compiler-owned `byte_get`/`Option<u8>` match. Anything else
    /// fails closed as malformed HIR because source resolution rejected it
    /// with `SPX-T252`.
    pub(super) fn validate_while_admission(
        &self,
        expression: &ResolvedExpr,
    ) -> Result<(), Diagnostic> {
        self.validate_iterator_body(expression, None, None)
    }
    fn is_owned_iterator_record_item(
        &self,
        expression: &ResolvedExpr,
        owned_item: Option<&ResolvedBinding>,
    ) -> bool {
        owned_item.is_some_and(|item| {
            item.ownership == OwnershipMode::Own
                && expression.ownership == OwnershipMode::Own
                && expression.ty == item.ty
                && crate::hir::owned_leaf_collection::runtime_element(
                    &self.program.declarations,
                    &item.ty,
                )
                && matches!(&expression.kind, ResolvedExprKind::Place(place)
                    if place.root == item.id && place.projections.is_empty())
        })
    }
    fn validate_iterator_body(
        &self,
        expression: &ResolvedExpr,
        owned_item: Option<&ResolvedBinding>,
        finite_scratch: Option<&crate::finite_byte_scratch::ResolvedScratch<'_>>,
    ) -> Result<(), Diagnostic> {
        let mut at = expression.span;
        self.visit_iterator_body(expression, owned_item, finite_scratch, &mut at)
            .map_err(|refusal| refusal.refused_at(at))
    }
    /// `at` is the expression under inspection, so any refusal names it.
    fn visit_iterator_body(
        &self,
        expression: &ResolvedExpr,
        owned_item: Option<&ResolvedBinding>,
        finite_scratch: Option<&crate::finite_byte_scratch::ResolvedScratch<'_>>,
        at: &mut crate::ast::Span,
    ) -> Result<(), Diagnostic> {
        let mut pending = field_scope::Pending::new(expression, owned_item.is_some());
        while let Some(expression) = pending.pop() {
            *at = expression.span;
            match &expression.kind {
                ResolvedExprKind::LexicalExit {
                    kind: crate::ast::LexicalExitKind::Return,
                    value,
                    ..
                } => {
                    if let Some(value) = value {
                        // Only the direct whole-owner handoff belongs to the
                        // once-only function result domain. Calls and every
                        // other operand retain independent loop admission.
                        if !crate::hir::lexical_exit::return_operand::resolved_owner_handoff(value)
                        {
                            pending.push(value);
                        }
                    }
                }
                ResolvedExprKind::LexicalExit { value, .. } => {
                    if let Some(value) = value {
                        pending.push(value);
                    }
                }
                ResolvedExprKind::Closure { captures, .. } => {
                    pending.extend(captures.iter().rev().map(|capture| &capture.value));
                }
                ResolvedExprKind::FunctionReference { .. } | ResolvedExprKind::Invoke { .. } => {
                    pending.extend(self.while_callable_arguments(expression)?.into_iter().rev());
                }
                ResolvedExprKind::Int(_)
                | ResolvedExprKind::Int32(_)
                | ResolvedExprKind::Uint32(_)
                | ResolvedExprKind::Char(_)
                | ResolvedExprKind::Uint8(_)
                | ResolvedExprKind::Usize(_)
                | ResolvedExprKind::Float32(_)
                | ResolvedExprKind::Float64(_)
                | ResolvedExprKind::Bool(_) => {}
                ResolvedExprKind::Place(place) => {
                    // Owned String Loops v1: a whole String binding may be
                    // read or consumed; ordinary ownership replay and the
                    // loop-invariant cleanup state authenticate the use.
                    // String Collections v1 maps are read and reopened the
                    // same way, only as map-operation operands.
                    // Owned String Loops v2: a whole Copy-payload variant
                    // place may be a match scrutinee; moving an outer one
                    // still fails the loop-entry state equality.
                    let whole_string = (crate::hir::owned_leaf_collection::copy_or_leaf_admitted(
                        &self.program.declarations,
                        &expression.ty,
                    ) || matches!(
                        expression.ty,
                        ResolvedType::String | ResolvedType::StringMap
                    ) || crate::map_ops::is_collection(&expression.ty)
                        || crate::hir::copy_record_collection::reassignable(
                            &self.program.declarations,
                            &expression.ty,
                        )
                        || crate::loop_calls::resolved_string_vec(&expression.ty)
                        // A list of records of scalars that an iteration makes
                        // or moves, as a list literal and a field of a row.
                        || crate::hir::copy_record_collection::is_vec(
                            &self.program.declarations,
                            &expression.ty,
                        )
                        || crate::loop_calls::resolved_text_variant(
                            &self.program.declarations,
                            &expression.ty,
                        )
                        || crate::loop_calls::resolved_copy_class(
                            &self.program.declarations,
                            &expression.ty,
                        )
                        || (matches!(expression.ty, ResolvedType::Nominal { .. })
                            && crate::loop_calls::resolved_match_scrutinee_admitted(
                                &self.program.declarations,
                                &expression.ty,
                            )))
                        && place.projections.is_empty();
                    // A field of a Copy record is copied like the record.
                    let projected_copy = !place.projections.is_empty()
                        && expression.ownership == OwnershipMode::Value
                        && crate::hir::copy_record_collection::reassignable(
                            &self.program.declarations,
                            &expression.ty,
                        );
                    let named_str = expression.ty == ResolvedType::Str
                        && expression.ownership == OwnershipMode::Borrow
                        && place.projections.is_empty();
                    let cursor_borrow = expression.ownership == OwnershipMode::Borrow
                        && place.projections.is_empty()
                        && crate::hir::iterator_loop::is_owner_renewal_record(
                            &self.program.declarations,
                            &expression.ty,
                        );
                    let projected_text = expression.ty == ResolvedType::String
                        && crate::hir::owned_leaf_collection::projected_leaf_admitted(
                            &self.program.declarations,
                            place,
                            &expression.ty,
                        );
                    // A name that holds a function over Copy scalars is neither
                    // an owner nor a scalar: reading it copies a reference.
                    let function_value = place.projections.is_empty()
                        && crate::loop_calls::resolved_scalar_function(&expression.ty);
                    if !whole_string
                        && !function_value
                        && !projected_copy
                        && !projected_text
                        && !crate::hir::owned_collection_record::projected_field(
                            &self.program.declarations,
                            place,
                            &expression.ty,
                        )
                        && !named_str
                        && !cursor_borrow
                        && !self.is_owned_iterator_record_item(expression, owned_item)
                        && !pending.admits(expression)
                        && (!crate::hir::is_scalar_resolved_type(&expression.ty)
                            || expression.ownership != OwnershipMode::Value)
                    {
                        return Err(hir_error(
                            "while loop places must be Copy scalars outside an indexed byte read",
                        ));
                    }
                }
                // Owned String Loops v1: a literal allocates one owned String
                // in the per-iteration body region.
                ResolvedExprKind::String(_) | ResolvedExprKind::BorrowedUtf8Literal(_) => {}
                ResolvedExprKind::VecFieldRead { args, .. }
                | ResolvedExprKind::RowLoan { args, .. } => {
                    let [_, index] = args.as_slice() else {
                        return Err(hir_error("scoped vector read loop shape is invalid"));
                    };
                    pending.push(index);
                }
                ResolvedExprKind::LiteralFormat { args, .. } => pending.extend(args.iter().rev()),
                ResolvedExprKind::ArrayU8(_) | ResolvedExprKind::RepeatArrayU8 { .. } => {
                    return Err(hir_error("while loops cannot contain fixed-array literals"));
                }
                ResolvedExprKind::BorrowPlace { operation, place } => {
                    // Ordinary expression replay independently authenticates
                    // the live String owner and its canonical shared loan.
                    let exact_byte = owned_buffer::iterator_byte_view_is_admitted(
                        expression,
                        owned_item,
                        finite_scratch,
                    );
                    let exact_view = owned_buffer::fixed_array_view(self, expression)
                        || exact_byte
                        || (operation.as_str() == crate::byte_ops::STRING_AS_STR_ID
                            && expression.ty == ResolvedType::Str)
                        || (operation.as_str() == crate::byte_ops::STR_AS_BYTES_ID
                            && expression.ty == ResolvedType::SliceU8)
                        || (operation.as_str() == crate::stdin_stream_ops::CHUNK_ID
                            && expression.ty == ResolvedType::SliceU8);
                    if !exact_view
                        || expression.ownership != OwnershipMode::Borrow
                        || (!place.projections.is_empty()
                            && !(matches!(
                                operation.as_str(),
                                crate::byte_ops::STRING_AS_STR_ID
                                    | crate::byte_ops::STR_AS_BYTES_ID
                            ) && crate::hir::projected_string_view::path_admitted(
                                &self.program.declarations,
                                &place.projections,
                            )))
                    {
                        return Err(hir_error("while loops cannot construct byte views"));
                    }
                }
                ResolvedExprKind::ByteRange {
                    source, start, end, ..
                } => {
                    let ResolvedExprKind::Place(place) = &source.kind else {
                        return Err(hir_error(
                            "while loop byte ranges require an existing byte-slice alias",
                        ));
                    };
                    if !place.projections.is_empty()
                        || (!self.byte_slice_aliases.contains_key(&place.root)
                            && self
                                .program
                                .declarations
                                .byte_slice_provenance(&place.root)
                                .is_none())
                    {
                        return Err(hir_error(
                            "while loop byte range lacks authenticated slice provenance",
                        ));
                    }
                    pending.push(end);
                    pending.push(start);
                }
                ResolvedExprKind::HostCommandCall(call) => {
                    pending.extend(
                        self.while_host_command_scalar_arguments(expression, call)?
                            .into_iter()
                            .rev(),
                    );
                }
                ResolvedExprKind::Unary { value, .. } => pending.push(value),
                ResolvedExprKind::Binary { left, right, .. } => {
                    pending.push(right);
                    pending.push(left);
                }
                ResolvedExprKind::If {
                    condition,
                    then_branch,
                    else_branch,
                } => {
                    pending.push(else_branch);
                    pending.push(then_branch);
                    pending.push(condition);
                }
                ResolvedExprKind::Block { statements, tail }
                | ResolvedExprKind::VecConstructor {
                    statements, tail, ..
                } => {
                    pending.push(tail);
                    for statement in statements.iter().rev() {
                        let renewal = if let ResolvedStatement::Assign {
                            binding,
                            field: None,
                            value,
                            ..
                        } = statement
                        {
                            (self.byte_helpers.map_or_else(
                                || {
                                    crate::loop_calls::byte_writer::assignment(
                                        self.program,
                                        binding,
                                        value,
                                    )
                                },
                                |helpers| helpers.admits(binding, value),
                            ) || crate::hir::iterator_loop::is_record_owner_renewal(
                                self.program,
                                binding,
                                value,
                            ))
                            .then_some(value)
                        } else {
                            None
                        };
                        if let Some(value) = renewal {
                            let ResolvedExprKind::Call { callee, args, .. } = &value.kind else {
                                unreachable!("record renewal admission requires a call")
                            };
                            let target = self
                                .program
                                .resolve_call_target(callee, None)
                                .ok_or_else(|| hir_error("record renewal target disappeared"))?;
                            // The consumed owner and exact named record/view borrows
                            // were authenticated by `is_record_owner_renewal`.
                            // Ordinary loan replay independently checks view roots
                            // and rejects aliasing the consumed owner.
                            // Copy arguments remain ordinary loop expressions;
                            // replay them so a pure renewal wrapper cannot hide
                            // a disallowed nested/effectful computation.
                            pending.extend(target.params.iter().zip(args).rev().filter_map(
                                |(parameter, argument)| {
                                    (parameter.ownership == OwnershipMode::Value)
                                        .then_some(argument)
                                },
                            ));
                            continue;
                        }
                        for index in (0..statement.child_count()).rev() {
                            let child = statement
                                .child(index)
                                .ok_or_else(|| hir_error("while statement child is missing"))?;
                            pending.push(child);
                        }
                    }
                }
                ResolvedExprKind::Call {
                    callee,
                    instance,
                    type_arguments,
                    args,
                } => {
                    if callee.as_str() == crate::stdin_stream_ops::EOF_ID {
                        if instance.is_some()
                            || !type_arguments.is_empty()
                            || expression.ty != ResolvedType::Bool
                            || !matches!(args.as_slice(), [argument] if crate::stdin_stream_ops::is_reader(&argument.ty) && matches!(&argument.kind, ResolvedExprKind::Place(place) if place.projections.is_empty()))
                        {
                            return Err(hir_error("invalid streaming EOF inspection in while"));
                        }
                        continue;
                    }
                    // Recursive Variants v1: a node is Copy data that the call of
                    // the host releases, so an iteration owns nothing of it.
                    // Ordinary replay authenticates the call and its field.
                    // The same holds for the copy of a text that it refers to.
                    if let Some(value) = crate::recursive_variants::node_value(expression)
                        .or_else(|| crate::recursive_variants::text_value(expression))
                    {
                        pending.push(value);
                        continue;
                    }
                    if let Some(instance) = instance {
                        // Copy data and lent vectors only: no operand or result
                        // needs a per-iteration owner. A lent vector is a whole
                        // name of the parameter's type; the others are replayed.
                        // The proof of a template may reach an instance that the
                        // program does not hold: the callee's template gives its
                        // signature, as for a call outside a loop.
                        let proved;
                        let (params, return_type, effects) = match self
                            .program
                            .resolve_call_target(callee, Some(instance))
                        {
                            Some(target) => (&target.params, &target.return_type, &target.effects),
                            None if self.proof_generic_calls => {
                                proved = generic_template::proof_signature(
                                    self.program,
                                    callee,
                                    Some(instance),
                                    type_arguments,
                                )?;
                                (&proved.0, &proved.1, &proved.2)
                            }
                            None => {
                                return Err(hir_error("while loops cannot contain generic calls"))
                            }
                        };
                        if params.len() != args.len()
                            || !crate::loop_calls::resolved_generic_call_admitted(
                                params,
                                return_type,
                                effects,
                                type_arguments,
                            )
                        {
                            return Err(hir_error("while loops cannot contain generic calls"));
                        }
                        for (argument, parameter) in args.iter().zip(params).rev() {
                            if parameter.ownership != OwnershipMode::Borrow {
                                pending.push(argument);
                            } else if parameter.ty != argument.ty
                                || !matches!(&argument.kind, ResolvedExprKind::Place(place)
                                    if place.projections.is_empty()
                                        || crate::hir::owned_collection_record::projected_field(
                                            &self.program.declarations, place, &argument.ty))
                                || !matches!(
                                    argument.ownership,
                                    OwnershipMode::Own | OwnershipMode::Borrow
                                )
                            {
                                return Err(hir_error(
                                    "while loop borrowed Vec helper requires a whole named Copy-scalar Vec",
                                ));
                            }
                        }
                        continue;
                    }
                    let vec_operation = crate::vec_ops::by_id(callee.as_str());
                    if !type_arguments.is_empty()
                        && vec_operation.is_none()
                        && crate::map_ops::by_id(callee.as_str()).is_none()
                    {
                        return Err(hir_error("while loops cannot contain generic calls"));
                    }
                    if let Some(operation) = vec_operation {
                        if !operation.admitted_in_while()
                            || type_arguments.len() != 1
                            || !(crate::vec_ops::resolved_element_is_admitted(&type_arguments[0])
                                || crate::hir::owned_leaf_collection::vec_element_admitted(
                                    &self.program.declarations,
                                    &type_arguments[0],
                                ))
                            || args.len() != operation.arity()
                            || args.iter().enumerate().any(|(index, argument)| {
                                !operation.accepts_resolved(index, &argument.ty, &type_arguments[0])
                            })
                            || (expression.ty != operation.resolved_return_type(&type_arguments[0])
                                && crate::vec_ops::string_slot::inspect(expression).is_none())
                        {
                            return Err(hir_error(
                                "while loop vector operation is outside Owned Bounded Vec v1",
                            ));
                        }
                        // A constructor has no vector operand: its first
                        // argument is the capacity expression.
                        let scanned = usize::from(operation != crate::vec_ops::VecOp::WithCapacity);
                        pending.extend(args[scanned..].iter().rev());
                        continue;
                    }
                    if let Some(operation) = crate::str_ops::by_id(callee.as_str()) {
                        if args.len() != operation.arity()
                            || expression.ty != operation.return_type()
                            || expression.ownership != OwnershipMode::Value
                            || args.iter().zip(operation.param_types()).any(|(argument, ty)| {
                                argument.ty != *ty || if *ty == ResolvedType::Str {
                                    argument.ownership != OwnershipMode::Borrow
                                    || !(matches!(&argument.kind, ResolvedExprKind::Place(place) if place.projections.is_empty())
                                        || crate::vec_ops::string_slot::inspect(argument).is_some()
                                        || matches!(argument.kind, ResolvedExprKind::BorrowedUtf8Literal(_))
                                        || matches!(&argument.kind, ResolvedExprKind::BorrowPlace { operation, place }
                                            if operation.as_str() == crate::byte_ops::STRING_AS_STR_ID
                                                && (place.projections.is_empty()
                                                    || crate::hir::projected_string_view::path_admitted(
                                                        &self.program.declarations, &place.projections)))
                                        || matches!(&argument.kind, ResolvedExprKind::VecFieldRead { element, field, bytes: false, .. }
                                            if crate::hir::vec_field::field(&self.program.declarations, element, field)
                                                .is_some_and(|selected| selected.result_type(false) == Some(ResolvedType::Str))))
                                } else { argument.ownership != OwnershipMode::Value }
                            })
                        {
                            return Err(hir_error("loop text reads require exact immutable named borrowed-str inputs")
                                .with_help("bind each text first and pass its name: `let text = str\"abc\"; str_len_bytes(text)`"));
                        }
                        // Full expression replay authenticates each binding and
                        // immutable borrowed-str origin; these closed readers
                        // return only Copy data and cannot retain their inputs.
                        pending.extend(args.iter().filter(|argument| {
                            argument.ty != ResolvedType::Str
                                || matches!(
                                    argument.kind,
                                    ResolvedExprKind::Call { .. }
                                        | ResolvedExprKind::VecFieldRead { .. }
                                        | ResolvedExprKind::BorrowPlace { .. }
                                )
                        }));
                        continue;
                    }
                    if let Some(operation) = crate::map_ops::by_id(callee.as_str()) {
                        let (params, ty) = operation
                            .type_signature(type_arguments)
                            .ok_or_else(|| hir_error("loop collection signature is invalid"))?;
                        if args.len() != params.len()
                            || expression.ty != ty
                            || args.iter().zip(params).any(|(arg, param)| arg.ty != param)
                        {
                            return Err(hir_error("loop collection operands are invalid"));
                        }
                        pending.extend(args);
                        continue;
                    }
                    if let Some(operation) = crate::string_ops::by_id(callee.as_str()) {
                        if args.len() != operation.arity()
                            || expression.ty != operation.return_type()
                            || args
                                .iter()
                                .zip(operation.param_types())
                                .any(|(argument, ty)| argument.ty != *ty)
                        {
                            return Err(hir_error(
                                "while loop string operation is outside Owned String Loops v1",
                            ));
                        }
                        if operation == crate::string_ops::StringOp::FromUtf8
                            && matches!(&args[0].kind, ResolvedExprKind::Place(_))
                        {
                            // A named Slice is an existing immutable loan. Full
                            // replay authenticates its root, extent and lifetime;
                            // the copy cannot retain it across loop iterations.
                            if args[0].ownership != OwnershipMode::Borrow
                                || !matches!(&args[0].kind, ResolvedExprKind::Place(place) if place.projections.is_empty())
                            {
                                return Err(hir_error(
                                    "loop string_from_utf8 requires an authenticated borrowed slice",
                                ));
                            }
                            continue;
                        }
                        if operation == crate::string_ops::StringOp::FromStr {
                            // The conversion only copies an existing view; full
                            // expression replay authenticates its immutable loan.
                            // It cannot retain the borrowed input across iterations.
                            let input = &args[0];
                            let named_view = matches!(&input.kind, ResolvedExprKind::Place(place) if place.projections.is_empty())
                                || matches!(input.kind, ResolvedExprKind::VecFieldRead { .. });
                            let owner_view = matches!(&input.kind, ResolvedExprKind::BorrowPlace { operation, place }
                                if operation.as_str() == crate::byte_ops::STRING_AS_STR_ID
                                    && (place.projections.is_empty()
                                        || crate::hir::projected_string_view::path_admitted(
                                            &self.program.declarations, &place.projections)))
                                || crate::vec_ops::string_slot::inspect(input).is_some();
                            if input.ty != ResolvedType::Str
                                || input.ownership != OwnershipMode::Borrow
                                || !(named_view || owner_view)
                            {
                                return Err(hir_error(
                                    "loop string_from_str requires a named or record-field borrowed-str input",
                                )
                                .with_help(
                                    "bind the view first and copy the name: `let view = string_as_str(item.name); let text = string_from_str(view);`",
                                ));
                            }
                            // Do not skip the inline view: ordinary loop/view
                            // replay still authenticates its exact live owner.
                            pending.push(input);
                            continue;
                        }
                        pending.extend(args.iter().rev());
                        continue;
                    }
                    if let Some(operation) = crate::byte_ops::by_id(callee.as_str()) {
                        if finite_scratch.is_some_and(|proof| proof.permits(expression)) {
                            pending.extend(args.iter().rev());
                            continue;
                        }
                        owned_buffer::require_admitted_while_operation(
                            self,
                            expression,
                            callee,
                            operation,
                            args,
                            owned_item,
                            finite_scratch,
                        )?;
                        // Owned-buffer admission authenticates the moved owner
                        // and, for the one-or-five store, its distinct borrowed
                        // source. The generic scalar-place rule must not visit
                        // those two places; every scalar operand is replayed.
                        pending.extend(
                            args.iter()
                                .enumerate()
                                .rev()
                                .filter(|(index, argument)| {
                                    // A field read by position evaluates its index.
                                    (*index != 0
                                        || matches!(
                                            argument.kind,
                                            ResolvedExprKind::VecFieldRead { .. }
                                        ))
                                        && !(matches!(
                                            operation,
                                            crate::byte_ops::ByteOp::Set1Or5
                                                | crate::byte_ops::ByteOp::Set1Or6Or48
                                        ) && *index == 3)
                                })
                                .map(|(_, argument)| argument),
                        );
                        continue;
                    }
                    let target =
                        self.program
                            .resolve_call_target(callee, None)
                            .ok_or_else(|| {
                                hir_error(format!("while loop call `{callee}` is not indexed"))
                            })?;
                    // A loop may call an effect-free bounded-read helper. A
                    // borrowed slice cannot escape because the result remains
                    // scalar; transitive allocation/call cycles are still
                    // rejected by the byte-capacity analysis after HIR replay.
                    if crate::stdin_stream_ops::resolved_forward_signature(target) {
                        if !crate::stdin_stream_ops::hir_reopen(
                            expression,
                            &match args.as_slice() {
                                [argument] => match &argument.kind {
                                    ResolvedExprKind::Place(place) => place.root.clone(),
                                    _ => {
                                        return Err(hir_error(
                                            "forwarding helper requires a named reader",
                                        ));
                                    }
                                },
                                _ => {
                                    return Err(hir_error("forwarding helper requires one reader"));
                                }
                            },
                        ) {
                            return Err(hir_error("invalid reader forwarding call"));
                        }
                        continue;
                    }
                    let byte_helper = self.byte_helpers.map_or_else(
                        || crate::loop_calls::byte_writer::resolved_target(self.program, target),
                        |helpers| helpers.target(target),
                    );
                    let scalar_signature = byte_helper
                        || crate::loop_calls::effects_admitted(&target.effects)
                        && crate::loop_calls::resolved_call_result_admitted(&self.program.declarations, &target.effects, &target.return_type)
                        && target.params.iter().zip(args).enumerate().all(|(index, (param, argument))| {
                            crate::loop_calls::resolved_param_admitted(&self.program.declarations, param.ownership, &param.ty)
                                || crate::loop_calls::resolved_receiver_admitted(&self.program.declarations, target, index)
                                || (param.ownership == OwnershipMode::Borrow
                                    && crate::hir::iterator_loop::is_owner_renewal_record(
                                        &self.program.declarations,
                                        &param.ty,
                                    ))
                                || (param.ownership == OwnershipMode::Own
                                    && argument.ownership == OwnershipMode::Own
                                    && param.ty == argument.ty
                                    && owned_item.is_some_and(|item| item.ty == param.ty
                                        && matches!(&argument.kind, ResolvedExprKind::Place(place)
                                            if place.root == item.id && place.projections.is_empty())))
                        });
                    if !scalar_signature {
                        if let Some(class) = self
                            .program
                            .declarations
                            .declaration(callee)
                            .and_then(|method| method.owner.as_ref())
                            .filter(|owner| {
                                self.program
                                    .declarations
                                    .declaration(owner)
                                    .is_some_and(|owner| owner.kind == DeclarationKind::Class)
                            })
                        {
                            return Err(crate::loop_calls::exact_method_call_refusal(
                                &self.program.declarations,
                                callee,
                                class,
                                expression.span,
                            ));
                        }
                        return Err(hir_error(format!(
                            "while loop call `{callee}` is not a scalar-value function"
                        )));
                    }
                    // An inherited method takes its receiver through an upcast.
                    if let Some(ResolvedExprKind::Upcast { source }) =
                        args.first().map(|receiver| &receiver.kind)
                    {
                        if let ResolvedType::Nominal { declaration, .. } = &source.ty {
                            if !crate::loop_calls::resolved_copy_class(
                                &self.program.declarations,
                                &source.ty,
                            ) {
                                return Err(crate::loop_calls::exact_method_call_refusal(
                                    &self.program.declarations,
                                    callee,
                                    declaration,
                                    expression.span,
                                ));
                            }
                        }
                    }
                    for (argument, parameter) in args.iter().zip(&target.params).rev() {
                        if byte_helper {
                            pending.push(argument);
                            continue;
                        }
                        if parameter.ty == ResolvedType::SliceU8 {
                            let ResolvedExprKind::Place(place) = &argument.kind else {
                                return Err(hir_error(
                                    "while loop bounded-read call requires named slice aliases",
                                ).with_help(
                                    "bind the slice view to a named variable before the call, then pass that name; keep its owner alive through its last use",
                                ));
                            };
                            if !place.projections.is_empty()
                                || (!self.byte_slice_aliases.contains_key(&place.root)
                                    && self
                                        .program
                                        .declarations
                                        .byte_slice_provenance(&place.root)
                                        .is_none())
                            {
                                return Err(hir_error(format!(
                                    "while loop bounded-read call slice `{}` lacks authenticated provenance",
                                    place.root
                                )));
                            }
                        } else if parameter.ownership == OwnershipMode::Borrow
                            // A vector in a field of a record is no cursor. The
                            // branch below admits one of Copy scalars there.
                            && !(crate::vec_ops::resolved_copy_vec(&parameter.ty)
                                && matches!(&argument.kind, ResolvedExprKind::Place(place)
                                    if !place.projections.is_empty()))
                            && (crate::hir::iterator_loop::is_owner_renewal_record(
                                &self.program.declarations,
                                &parameter.ty,
                            ) || crate::hir::owned_leaf_collection::layout(
                                &self.program.declarations,
                                &parameter.ty,
                            )
                            .is_some())
                        {
                            // Row Loan v1 descriptors are replayed against their
                            // exact traversal and proven callee by `hir::row_loan`.
                            if !matches!(&argument.kind, ResolvedExprKind::Place(place)
                                if place.projections.is_empty()
                                    && matches!(argument.ownership,
                                        OwnershipMode::Own | OwnershipMode::Borrow))
                                && !matches!(&argument.kind, ResolvedExprKind::RowLoan { .. })
                            {
                                return Err(hir_error(
                                    "while loop owner observer requires a whole named cursor",
                                ));
                            }
                        } else if parameter.ownership == OwnershipMode::Borrow
                            && (crate::vec_ops::resolved_copy_vec(&parameter.ty)
                                || crate::hir::owned_leaf_collection::is_copy_or_leaf_vec(
                                    &self.program.declarations,
                                    &parameter.ty,
                                ))
                        {
                            if parameter.ty != argument.ty
                                || !matches!(&argument.kind, ResolvedExprKind::Place(place)
                                    if (place.projections.is_empty()
                                        || crate::hir::owned_collection_record::projected_field(&self.program.declarations, place, &argument.ty))
                                        && matches!(argument.ownership,
                                            OwnershipMode::Own | OwnershipMode::Borrow))
                            {
                                return Err(hir_error(
                                    "while loop borrowed Vec helper requires a whole named Copy-scalar Vec",
                                ));
                            }
                        } else if parameter.ownership != OwnershipMode::Own
                            || parameter.ty == ResolvedType::String
                            || crate::loop_calls::resolved_string_vec(&parameter.ty)
                            || crate::loop_calls::resolved_text_variant(
                                &self.program.declarations,
                                &parameter.ty,
                            )
                            || crate::hir::owned_leaf_collection::layout(
                                &self.program.declarations,
                                &parameter.ty,
                            )
                            .is_some()
                        {
                            // Loop Calls v1: a consumed String or Vec<string> is an
                            // ordinary body operand; replay authenticates the
                            // move and the region releases what it leaves.
                            pending.push(argument);
                        }
                    }
                }
                ResolvedExprKind::NativeRustImportCall(_) => {
                    return Err(hir_error(
                        "while loops cannot contain native Rust import calls",
                    ));
                }
                // The prefix of a Copy class is a Copy value like the class.
                ResolvedExprKind::Upcast { source } => {
                    if ![&source.ty, &expression.ty].into_iter().all(|ty| {
                        crate::loop_calls::resolved_copy_class(&self.program.declarations, ty)
                    }) {
                        return Err(hir_error(
                            "while loops upcast only classes with only Copy scalar fields",
                        ));
                    }
                    pending.push(source);
                }
                ResolvedExprKind::Project { base, .. } => {
                    if !crate::hir::owned_leaf_collection::copy_or_leaf_admitted(
                        &self.program.declarations,
                        &base.ty,
                    ) && !crate::hir::copy_record_collection::reassignable(
                        &self.program.declarations,
                        &base.ty,
                    ) && !crate::hir::owned_collection_record::admitted(
                        &base.ty,
                        &self.program.declarations,
                    ) {
                        return Err(hir_error("while loops cannot project record fields"));
                    }
                    pending.push(base);
                }
                ResolvedExprKind::ConstructRecord { fields, .. } => {
                    if !crate::hir::owned_leaf_collection::copy_or_leaf_admitted(
                        &self.program.declarations,
                        &expression.ty,
                    ) && !crate::hir::copy_record_collection::reassignable(
                        &self.program.declarations,
                        &expression.ty,
                    ) {
                        return Err(hir_error("while loops cannot construct records"));
                    }
                    pending.extend(fields.iter().rev().map(|field| &field.value));
                }
                ResolvedExprKind::ConstructVariant { fields, .. } => {
                    let copied = expression.ownership == OwnershipMode::Value
                        && crate::variant_guards::copy_variant(
                            &self.program.declarations,
                            &expression.ty,
                        );
                    let owned = expression.ownership == OwnershipMode::Own
                        && crate::loop_calls::resolved_text_variant(
                            &self.program.declarations,
                            &expression.ty,
                        );
                    if !copied && !owned {
                        return Err(hir_error(
                            "while loop variant construction requires Copy scalar or string payloads",
                        ));
                    }
                    pending.extend(fields.iter().rev().map(|field| &field.value));
                }
                ResolvedExprKind::UpdateRecord { base, fields, .. } => {
                    if base.ty != expression.ty
                        || expression.ownership != OwnershipMode::Value
                        || !crate::hir::copy_record_collection::reassignable(
                            &self.program.declarations,
                            &expression.ty,
                        )
                    {
                        return Err(hir_error("while loops cannot update records"));
                    }
                    pending.extend(fields.iter().rev().map(|field| &field.value));
                    pending.push(base);
                }
                // Owned String Loops v2: a match over a Copy scalar or a
                // Copy-payload variant binds only Copy values, so it is
                // cleanup-inert; its arms may yield a `string`, which joins
                // like any branch result in the body region.
                // Consuming record traversal also admits `match own` on the
                // exact protocol item. Ordinary replay transfers its Bytes
                // leaves into the selected arm and settles them in that region.
                ResolvedExprKind::Match {
                    mode,
                    scrutinee,
                    arms,
                    ..
                } => {
                    let owned_record = *mode == ResolvedMatchMode::Own
                        && self.is_owned_iterator_record_item(scrutinee, owned_item);
                    // An owned variant with a text belongs to the iteration:
                    // `match own` moves the payload of the active case into
                    // the arm region, which releases it; a borrowing match
                    // leaves the value to the end of the body.
                    let owned_text = *mode != ResolvedMatchMode::Value
                        && crate::loop_calls::resolved_text_variant(
                            &self.program.declarations,
                            &scrutinee.ty,
                        );
                    if !(owned_record
                        || owned_text
                        || crate::loop_calls::resolved_match_scrutinee_admitted(
                            &self.program.declarations,
                            &scrutinee.ty,
                        ))
                        // A match whose every arm exits yields nothing.
                        || !(expression.ty == ResolvedType::Never
                            || crate::loop_calls::resolved_result_admitted(
                                &self.program.declarations,
                                &expression.ty,
                            ))
                    {
                        return Err(hir_error(
                            "while loop match is outside the Copy-scrutinee profile",
                        )
                        .with_help(
                            "match a Copy scalar or a variant with only Copy scalar payloads, or write `match own` for a variant that holds a `string`, and give at least one arm a value: `match option { Some(v) => { total += v; 0 }, None => { break; }, }`",
                        ));
                    }
                    for arm in arms.iter().rev() {
                        if owned_record {
                            let fields = field_scope::fields(
                                &self.program.declarations,
                                owned_item.expect("authenticated owned item"),
                                arm,
                            )?;
                            pending.push_scoped(&arm.value, Some(fields));
                        } else {
                            pending.push(&arm.value);
                        }
                        if let Some(guard) = &arm.guard {
                            pending.push(guard);
                        }
                    }
                    pending.push(scrutinee);
                }
                ResolvedExprKind::Try { .. } | ResolvedExprKind::TryOption { .. } => {
                    return Err(hir_error(
                        "while loops cannot contain postfix `?` propagation",
                    ));
                }
                // Resumable Effects control profile (issue #296): a direct
                // statement-value `yield` may suspend inside a loop body; its
                // request is an ordinary scalar operand. Placement is owned by
                // `parser::yields` and re-checked by the control lowering.
                ResolvedExprKind::Yield { request } => pending.push(request),
            }
        }
        pending.finish()
    }

    pub(super) fn validate_loop_pair(
        &self,
        condition: &ResolvedExpr,
        body: &ResolvedExpr,
    ) -> Result<(), Diagnostic> {
        if self.selected_loop(condition, body) {
            // The joined source/HIR selection replaces only this loop-shape check.
            return Ok(());
        }
        if crate::finite_row_construction::resolved(self.program, condition, body).is_some() {
            // The independent exact constructor proof replaces only this loop-shape check.
            // Every node still passes ordinary type/ownership/loan/cleanup validation.
            return Ok(());
        }
        if crate::finite_owned_record_loop::resolved(self.program, condition, body).is_some() {
            // Capacity-only shape fact. Ordinary type, ownership, loan and cleanup
            // checks still visit every node and every lexical exit.
            return Ok(());
        }
        if let Some(protocol) = crate::hir::iterator_loop::recognize(condition, body) {
            if !crate::iterator_ops::step_shape(&self.program.declarations, &protocol.step.ty) {
                return Err(hir_error("iterator loop has unauthenticated Step metadata"));
            }
            let finite = crate::finite_byte_scratch::resolved(self.program, condition, body);
            self.validate_iterator_body(
                protocol.authored_body,
                protocol.owned_item,
                finite.as_ref(),
            )
        } else {
            self.validate_while_admission(condition)?;
            self.validate_while_admission(body)
        }
    }
}
/// Owned String Loops v1: `text = string_concat(text, …)` consumed the
/// unique current generation of `text` as its first argument; the assignment
/// publishes the next generation into the same binding.
pub(super) fn reopen_string(scope: &mut dyn ScopeWrite, id: &ValueId) -> Result<(), Diagnostic> {
    let target = scope
        .get_mut(id)?
        .ok_or_else(|| hir_error("string append target is missing"))?;
    if target.availability != Availability::Moved
        || !target.active_loans.is_empty()
        || target.ownership != OwnershipMode::Own
        || !(matches!(target.ty, ResolvedType::String | ResolvedType::StringMap)
            || crate::map_ops::is_collection(&target.ty))
    {
        let refusal = hir_error("string append did not consume its unique String owner");
        return Err(if target.active_loans.is_empty() {
            refusal
        } else {
            refusal.with_help(string_replacement::VIEW_HELP)
        });
    }
    target.availability = Availability::Available;
    target.moved_places.clear();
    target.definitely_partial.clear();
    Ok(())
}

pub(super) fn reopen_step(scope: &mut dyn ScopeWrite, id: &ValueId) -> Result<(), Diagnostic> {
    let target = scope
        .get_mut(id)?
        .ok_or_else(|| hir_error("iterator replacement target is missing"))?;
    if target.availability != Availability::Moved
        || !target.active_loans.is_empty()
        || target.ownership != OwnershipMode::Own
        || !crate::iterator_ops::is_step(&target.ty)
    {
        return Err(hir_error(
            "iterator replacement did not consume its unique Step owner",
        ));
    }
    target.availability = Availability::Available;
    target.moved_places.clear();
    target.definitely_partial.clear();
    Ok(())
}
