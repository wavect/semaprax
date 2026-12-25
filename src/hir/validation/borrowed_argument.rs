//! Span-aware HIR validation for borrowed byte arguments and views.

use super::*;

pub(super) fn hir_diagnostic_at_span(diagnostic: Diagnostic, span: crate::ast::Span) -> Diagnostic {
    diagnostic.refused_at(span)
}

pub(super) fn hir_error_at_span(span: crate::ast::Span, message: impl Into<String>) -> Diagnostic {
    hir_diagnostic_at_span(hir_error(message), span)
}

impl<'a> HirValidator<'a> {
    /// The owner that a view operand reads directly: `string_as_str(owner)`
    /// and the other views of one place, a slot of a text vector, or a field
    /// of a row vector.
    pub(super) fn view_operand_origin(operand: &ResolvedExpr) -> Option<&Place> {
        if !matches!(operand.ty, ResolvedType::Str | ResolvedType::SliceU8) {
            return None;
        }
        let source = match &operand.kind {
            ResolvedExprKind::BorrowPlace { place, .. } => return Some(place),
            ResolvedExprKind::Call { callee, args, .. }
                if matches!(
                    callee.as_str(),
                    crate::vec_ops::string_slot::ID | crate::vec_ops::string_slot::BYTES_ID
                ) =>
            {
                args.first()?
            }
            ResolvedExprKind::VecFieldRead { args, .. } => args.first()?,
            _ => return None,
        };
        match &source.kind {
            ResolvedExprKind::Place(place) => Some(place),
            _ => None,
        }
    }

    /// The owner that a call reads in place for a parameter that borrows it: a
    /// vector, map, set, record or byte owner. A text is not one; a text that a
    /// later argument could take is its own copy.
    pub(super) fn lent_argument(
        argument: &ResolvedExpr,
        parameter: OwnershipMode,
    ) -> Option<&Place> {
        match &argument.kind {
            ResolvedExprKind::Place(place)
                if parameter == OwnershipMode::Borrow
                    && argument.ownership == OwnershipMode::Own
                    && argument.ty != ResolvedType::String =>
            {
                Some(place)
            }
            // A byte view written in the argument is read by the call itself:
            // `file_stat(bytes_as_slice(path), take(path))`.
            ResolvedExprKind::BorrowPlace { place, .. }
                if parameter == OwnershipMode::Borrow && argument.ty == ResolvedType::SliceU8 =>
            {
                Some(place)
            }
            _ => None,
        }
    }

    /// The call reads a lent argument after every argument has run, so none of
    /// them may have moved it: `map_get_or(m, key, take(m))` read a freed map.
    /// `binding` is the root of `place` in the scope after the last argument.
    pub(super) fn require_lent_argument(
        place: &Place,
        binding: Option<&ValidationBinding>,
        span: crate::ast::Span,
    ) -> Result<(), Diagnostic> {
        match binding {
            Some(binding)
                if Self::place_availability(binding, &place.projections)
                    != Availability::Available =>
            {
                Err(hir_error_at_span(
                    span,
                    "SPX-T265: a later argument moves an owner that the call reads in place",
                ))
            }
            _ => Ok(()),
        }
    }

    /// A view that is the left operand of a comparison is read after the
    /// right operand has run, so the right operand may not have moved its
    /// owner: `names[0] == others[take(names)]` compared freed bytes.
    /// `binding` is the root of `place` in the scope after the right operand.
    pub(super) fn require_compared_view_owner(
        place: &Place,
        binding: Option<&ValidationBinding>,
        span: crate::ast::Span,
    ) -> Result<(), Diagnostic> {
        match binding {
            Some(binding)
                if Self::place_availability(binding, &place.projections)
                    != Availability::Available =>
            {
                Err(hir_error_at_span(
                    span,
                    "SPX-T265: the right operand moves the owner of a view that is compared",
                ))
            }
            _ => Ok(()),
        }
    }

    pub(super) fn validate_byte_view_place(
        &self,
        operation: crate::byte_ops::ByteOp,
        place: &Place,
        span: crate::ast::Span,
        scope: &dyn ScopeRead,
    ) -> Result<(), Diagnostic> {
        let binding = scope
            .get(&place.root)
            .ok_or_else(|| hir_error_at_span(span, "borrowed view root is out of scope"))?;
        if Self::place_availability(binding, &place.projections) != Availability::Available {
            return Err(hir_error_at_span(
                span,
                "borrowed view place is moved or conditionally moved",
            ));
        }
        let (place_ty, place_ownership) = self
            .resolve_place(place, binding)
            .map_err(|diagnostic| hir_diagnostic_at_span(diagnostic, span))?;
        if place.projections.is_empty() {
            // The source verifier admits this one fused HIR shape only for
            // `str_as_bytes(string_as_str(named_owner))`. Keep the owner root
            // explicit so loan replay and backends retain its identity.
            let composed_owned_string = operation == crate::byte_ops::ByteOp::StrAsBytes
                && place_ty == ResolvedType::String
                && place_ownership == OwnershipMode::Own
                && binding.ownership == OwnershipMode::Own;
            if !composed_owned_string && !operation.accepts_resolved(0, &place_ty) {
                return Err(hir_error_at_span(
                    span,
                    "borrowed view root has the wrong storage type",
                ));
            }
            return Ok(());
        }
        if matches!(
            operation,
            crate::byte_ops::ByteOp::StringAsStr | crate::byte_ops::ByteOp::StrAsBytes
        ) {
            if matches!(
                binding.ownership,
                OwnershipMode::Own | OwnershipMode::Borrow
            ) && matches!(place_ownership, OwnershipMode::Own | OwnershipMode::Borrow)
                && place_ty == ResolvedType::String
                && crate::hir::projected_string_view::admitted(
                    &self.program.declarations,
                    &binding.ty,
                    &place.projections,
                )
            {
                return Ok(());
            }
            return Err(hir_error_at_span(
                span,
                "projected String view requires an authenticated live record field path",
            ));
        }
        if operation != crate::byte_ops::ByteOp::BytesAsSlice
            || place.projections.is_empty()
            || place
                .projections
                .iter()
                .any(|projection| !matches!(projection, PlaceProjection::Field(_)))
            || binding.ownership != OwnershipMode::Own
            || !super::type_reachability::is_admitted_nested_owned_byte_record(
                &self.program.declarations,
                &binding.ty,
            )
            || place_ty != ResolvedType::Bytes
            || place_ownership != OwnershipMode::Own
        {
            return Err(hir_error_at_span(
                span,
                "projected byte view is outside the exact nested owned-Bytes field profile",
            ));
        }
        Ok(())
    }

    /// The expression walker has already checked the argument. Recheck its
    /// exact view root at the call boundary, including admitted String fields;
    /// a cached Slice type or a projection path alone cannot authorize a borrow.
    pub(super) fn validate_byte_slice_call_argument(
        &self,
        argument: &ResolvedExpr,
        scope: &dyn ScopeRead,
    ) -> Result<(), Diagnostic> {
        match &argument.kind {
            ResolvedExprKind::Call { .. }
                if crate::vec_ops::string_slot::inspect(argument).is_some() =>
            {
                Ok(())
            }
            ResolvedExprKind::VecFieldRead { .. } => Ok(()),
            ResolvedExprKind::Place(place)
                if place.projections.is_empty()
                    && self.byte_slice_aliases.contains_key(&place.root) =>
            {
                Ok(())
            }
            ResolvedExprKind::BorrowPlace { operation, place } => {
                if place.projections.is_empty() {
                    return Ok(());
                }
                let operation = crate::byte_ops::by_id(operation.as_str())
                    .filter(|op| op.return_type() == ResolvedType::SliceU8)
                    .ok_or_else(|| {
                        hir_error("byte-slice call argument has no exact view operation")
                    })?;
                self.validate_byte_view_place(operation, place, argument.span, scope)
            }
            ResolvedExprKind::ByteRange {
                operation, source, ..
            } if operation.as_str() == crate::byte_ops::RANGE_ID => {
                self.byte_range_origin(source, scope).map(|_| ())
            }
            _ => Err(hir_error(
                "byte-slice call argument lacks authenticated root provenance",
            )),
        }
    }

    #[cfg(test)]
    pub(super) fn validate_borrowed_bytes_call_argument(
        &self,
        call: &ResolvedExpr,
        argument: &ResolvedExpr,
        parameter: &ResolvedParam,
        parameter_index: usize,
        scope: &dyn ScopeRead,
    ) -> Result<(), Diagnostic> {
        self.validate_borrowed_bytes_call_argument_fields(
            call,
            argument,
            (&parameter.ty, parameter.ownership),
            parameter_index,
            scope,
        )
    }

    pub(super) fn validate_borrowed_bytes_call_argument_fields(
        &self,
        call: &ResolvedExpr,
        argument: &ResolvedExpr,
        parameter: (&ResolvedType, OwnershipMode),
        parameter_index: usize,
        scope: &dyn ScopeRead,
    ) -> Result<(), Diagnostic> {
        let (parameter_type, parameter_ownership) = parameter;
        if *parameter_type != ResolvedType::Bytes || parameter_ownership != OwnershipMode::Borrow {
            return Ok(());
        }
        let ResolvedExprKind::Call {
            type_arguments,
            instance,
            ..
        } = &call.kind
        else {
            return Err(hir_error_at_span(
                call.span,
                "borrowed Bytes argument is not attached to an exact call",
            ));
        };
        if instance.is_some() || !type_arguments.is_empty() {
            return Err(hir_error_at_span(
                call.span,
                "borrowed Bytes calls must be monomorphic source-defined calls",
            ));
        }
        let ResolvedExprKind::Place(place) = &argument.kind else {
            return Err(hir_error_at_span(
                argument.span,
                "borrowed Bytes call argument is not an exact storage place",
            ));
        };
        let binding = scope.get(&place.root).ok_or_else(|| {
            hir_error_at_span(argument.span, "borrowed Bytes call root is out of scope")
        })?;
        if Self::place_availability(binding, &place.projections) != Availability::Available {
            return Err(hir_error_at_span(
                argument.span,
                "borrowed Bytes call place is moved or conditionally moved",
            ));
        }
        let (place_ty, place_ownership) = self
            .resolve_place(place, binding)
            .map_err(|diagnostic| hir_diagnostic_at_span(diagnostic, argument.span))?;
        if place_ty != ResolvedType::Bytes || argument.ty != ResolvedType::Bytes {
            return Err(hir_error_at_span(
                argument.span,
                "borrowed Bytes call place has the wrong storage type",
            ));
        }
        let admitted = if place.projections.is_empty() {
            matches!(place_ownership, OwnershipMode::Own | OwnershipMode::Borrow)
        } else {
            !place.projections.is_empty()
                && place
                    .projections
                    .iter()
                    .all(|projection| matches!(projection, PlaceProjection::Field(_)))
                && binding.ownership == OwnershipMode::Own
                && place_ownership == OwnershipMode::Own
                && super::type_reachability::is_admitted_nested_owned_byte_record(
                    &self.program.declarations,
                    &binding.ty,
                )
        };
        if !admitted {
            return Err(hir_error_at_span(
                argument.span,
                "borrowed Bytes call is outside the exact named or nested owned-field profile",
            ));
        }
        if binding.ownership == OwnershipMode::Own {
            let argument = u16::try_from(parameter_index).map_err(|_| {
                hir_error_at_span(call.span, "borrowed Bytes argument index overflows")
            })?;
            if self
                .canonical_loans
                .id(&(call.id.clone(), LoanCause::BorrowedCall { argument }))
                .is_none()
            {
                return Err(hir_error_at_span(
                    call.span,
                    "borrowed Bytes call lacks its canonical shared-loan identity",
                ));
            }
        }
        Ok(())
    }
}
