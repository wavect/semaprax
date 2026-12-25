//! Scoped Vec reads stage a carrier reference before evaluating the index.
use super::*;

/// The fields that a row of one record has to have.
#[derive(Debug, PartialEq)]
pub(super) struct RowShape {
    record: hir::DeclarationId,
    /// In the order of their identities, which is the order in which a row
    /// holds them.
    fields: Vec<(hir::DeclarationId, ResolvedType)>,
}

impl RowShape {
    /// The shape of `element`, once the declarations admit it as an element.
    pub(super) fn of(declarations: &hir::DeclarationIndex, element: &ResolvedType) -> Option<Self> {
        let ResolvedType::Nominal {
            declaration,
            arguments,
        } = element
        else {
            return None;
        };
        if !arguments.is_empty() {
            return None;
        }
        let mut fields: Vec<_> = declarations
            .record_fields(declaration)?
            .iter()
            .map(|field| (field.id.clone(), field.ty.clone()))
            .collect();
        fields.sort_by(|left, right| left.0.cmp(&right.0));
        Some(Self {
            record: declaration.clone(),
            fields,
        })
    }

    pub(super) fn is_of(&self, element: &ResolvedType) -> bool {
        matches!(element, ResolvedType::Nominal { declaration, arguments }
            if arguments.is_empty() && *declaration == self.record)
    }

    /// Whether `row` is exactly one of the record: the rule of
    /// `owned_vec::record_matches_fields`, in one walk. Of a vector in a field
    /// it reads the element type, not every element.
    pub(super) fn holds(&self, row: &OwnedRecordValue) -> bool {
        row.record == self.record
            && row.fields.len() == self.fields.len()
            && row
                .fields
                .iter()
                .zip(&self.fields)
                .all(|((held, value), (declared, ty))| {
                    held == declared
                        && match value {
                            Value::Vec(vector) => {
                                crate::vec_ops::resolved_copy_vec(ty)
                                    && crate::vec_ops::resolved_vec_matches(ty, &vector.element)
                            }
                            _ => owned_vec::scalar_value_matches_type(value, ty),
                        }
                })
    }
}

/// What the declarations say about one read, found and checked at its first
/// evaluation. They do not change during an evaluation, so later ones need only
/// the checks of the row itself.
#[derive(Debug, PartialEq)]
pub(super) struct FieldRead {
    shape: RowShape,
    /// The field that is read, among those of the shape.
    position: usize,
    bytes: bool,
}

impl FieldRead {
    /// Check a read against the declarations and keep what they say.
    pub(super) fn of(
        declarations: &hir::DeclarationIndex,
        element: &ResolvedType,
        field: &hir::DeclarationId,
        bytes: bool,
    ) -> Option<Self> {
        hir::vec_field::field(declarations, element, field)
            .filter(|selected| selected.result_type(bytes).is_some())?;
        let shape = RowShape::of(declarations, element)?;
        Some(Self {
            position: shape.fields.iter().position(|(id, _)| id == field)?,
            shape,
            bytes,
        })
    }

    pub(super) fn is_of(
        &self,
        element: &ResolvedType,
        field: &hir::DeclarationId,
        bytes: bool,
    ) -> bool {
        self.reads_record(element)
            && self.shape.fields[self.position].0 == *field
            && self.bytes == bytes
    }

    pub(super) fn reads_record(&self, element: &ResolvedType) -> bool {
        self.shape.is_of(element)
    }

    /// The value that is read. `None` for a row that is not one of the record.
    pub(super) fn value<'v>(&self, row: &'v OwnedRecordValue) -> Option<&'v Value> {
        if !self.shape.holds(row) {
            return None;
        }
        row.fields.values().nth(self.position)
    }
}

/// `rows[i].text` as a `str`.
pub(super) fn is_text(expression: &ResolvedExpr) -> bool {
    matches!(
        expression.kind,
        ResolvedExprKind::VecFieldRead { bytes: false, .. }
    ) && expression.ty == ResolvedType::Str
}

/// Whether evaluating `expression` cannot change a row. Anything but a literal,
/// a name or the field of a row is refused.
pub(super) fn leaves_rows(expression: &ResolvedExpr) -> bool {
    match &expression.kind {
        ResolvedExprKind::Int(_)
        | ResolvedExprKind::Usize(_)
        | ResolvedExprKind::String(_)
        | ResolvedExprKind::BorrowedUtf8Literal(_)
        | ResolvedExprKind::Place(_) => true,
        ResolvedExprKind::VecFieldRead { args, .. } => matches!(
            args.as_slice(),
            [_, index] if matches!(
                index.kind,
                ResolvedExprKind::Place(_) | ResolvedExprKind::Usize(_)
            )
        ),
        // Another text that is only read, with or without its copy.
        ResolvedExprKind::Call { callee, args, .. } => {
            callee.as_str() == crate::string_ops::StringOp::FromStr.id()
                && matches!(args.as_slice(), [view] if is_text(view) && leaves_rows(view))
        }
        _ => false,
    }
}

impl Evaluator<'_> {
    /// Evaluate an operand of type `str` that its operation only reads, before
    /// `later` operands. The text of a row then stays in the row.
    pub(super) fn evaluate_view(
        &mut self,
        operand: &ResolvedExpr,
        later: &[ResolvedExpr],
        environment: &mut Environment,
        depth: usize,
    ) -> Result<Value, Flow> {
        let ResolvedExprKind::VecFieldRead {
            element,
            field,
            bytes,
            args,
            ..
        } = &operand.kind
        else {
            return self.evaluate(operand, environment, depth);
        };
        if !is_text(operand) || !later.iter().all(leaves_rows) {
            return self.evaluate(operand, environment, depth);
        }
        self.begin_expression(operand, depth)?;
        let read = self.evaluate_vec_field(element, field, *bytes, true, args, environment, depth);
        if matches!(read, Err(Flow::Failure(_))) {
            self.site_failure(operand);
        }
        read
    }

    /// Evaluate `string_from_str(rows[i].text)` for an operation that only reads
    /// it, with the steps and the charges of the copy that is not made. `None`
    /// evaluates nothing: the operand is another one, or its copy is a slot of
    /// the function's cleanup.
    pub(super) fn evaluate_uncopied(
        &mut self,
        operand: &ResolvedExpr,
        later: &[ResolvedExpr],
        environment: &mut Environment,
        depth: usize,
    ) -> Option<Result<Value, Flow>> {
        let ResolvedExprKind::Call {
            callee,
            instance: None,
            type_arguments,
            args,
        } = &operand.kind
        else {
            return None;
        };
        let [view] = args.as_slice() else {
            return None;
        };
        if !is_text(view)
            || !type_arguments.is_empty()
            || callee.as_str() != crate::string_ops::StringOp::FromStr.id()
            || environment.control.is_some()
            || self.checked_allocation.is_some()
            || !later.iter().all(leaves_rows)
        {
            return None;
        }
        Some(self.uncopied(operand, view, environment, depth))
    }

    fn uncopied(
        &mut self,
        operand: &ResolvedExpr,
        view: &ResolvedExpr,
        environment: &mut Environment,
        depth: usize,
    ) -> Result<Value, Flow> {
        self.begin_expression(operand, depth)?;
        self.charge()?;
        let value = self.evaluate_view(view, &[], environment, depth)?;
        let Value::BorrowedStr(text) = &value else {
            return Err(Flow::Guard("ill-typed borrowed string operand"));
        };
        self.charge_utf8_materialization(text.bytes.as_ref().len())?;
        Ok(value)
    }

    /// `in_place` keeps a text in its row, for an operand that is read at once.
    pub(super) fn evaluate_vec_field(
        &mut self,
        element: &ResolvedType,
        field: &hir::DeclarationId,
        bytes: bool,
        in_place: bool,
        args: &[ResolvedExpr],
        environment: &mut Environment,
        depth: usize,
    ) -> Result<Value, Flow> {
        let [source, index] = args else {
            return Err(Flow::Guard("invalid scoped vector read arity"));
        };
        let ResolvedExprKind::Place(place) = &source.kind else {
            return Err(Flow::Guard("scoped vector read has no named carrier"));
        };
        let address = field as *const hir::DeclarationId as usize;
        let known = self.frame_facts.field_reads.get(&address);
        let known = known.filter(|read| read.is_of(element, field, bytes));
        let (read, first) = match known {
            Some(read) => (Arc::clone(read), false),
            None => (
                FieldRead::of(self.declarations, element, field, bytes)
                    .map(Arc::new)
                    .ok_or(Flow::Guard("invalid scoped vector field identity"))?,
                true,
            ),
        };
        let mut source = environment
            .get(&place.root)
            .ok_or(Flow::Guard("scoped vector root is unavailable"))?;
        for projection in &place.projections {
            let hir::PlaceProjection::Field(field) = projection else {
                return Err(Flow::Guard("invalid scoped vector carrier projection"));
            };
            let Value::Record(record) = source else {
                return Err(Flow::Guard("scoped vector projection is not a record"));
            };
            source = record
                .fields
                .get(field)
                .ok_or(Flow::Guard("missing scoped vector carrier field"))?;
        }
        let Value::Vec(vector) = source else {
            return Err(Flow::Guard("scoped vector carrier is not live"));
        };
        if vector.element != *element {
            return Err(Flow::Guard("scoped vector element identity mismatch"));
        }
        // Arc clone retains only the abstract carrier reference; no semantic
        // owner, element copy, payload materialization or generation renewal.
        let vector = Arc::clone(vector);
        let Value::Usize(index) = self.evaluate(index, environment, depth)? else {
            return Err(Flow::Guard("scoped vector index is not usize"));
        };
        let row = usize::try_from(index)
            .ok()
            .and_then(|index| vector.values.get(index))
            .ok_or_else(|| self.index_failure(index, vector.values.len()))?;
        // The first evaluation asks the declarations about the row too.
        if first {
            if !owned_vec::element_value_matches_type(self.declarations, row, element) {
                return Err(Flow::Guard("scoped vector row is unauthenticated"));
            }
            self.frame_facts
                .field_reads
                .insert(address, Arc::clone(&read));
        }
        let Value::Record(row) = row else {
            return Err(Flow::Guard("scoped vector row is not a record"));
        };
        let value = read
            .value(row)
            .ok_or(Flow::Guard("scoped vector row is unauthenticated"))?;
        Ok(match value {
            Value::Int(v) => Value::Int(*v),
            Value::Int32(v) => Value::Int32(*v),
            Value::Uint8(v) => Value::Uint8(*v),
            Value::Usize(v) => Value::Usize(*v),
            Value::Char(v) => Value::Char(*v),
            Value::Float32(v) => Value::Float32(*v),
            Value::Float64(v) => Value::Float64(*v),
            Value::Bool(v) => Value::Bool(*v),
            Value::Bytes(v) => {
                Value::BorrowedSlice(Arc::new(self.fused.slice(v, place.root.clone())?))
            }
            Value::String(_) if in_place && !bytes => Value::BorrowedStr(BorrowedStrValue {
                invocation_root: place.root.clone().into(),
                bytes: static_text::Utf8Backing::RowField {
                    row: Arc::clone(row),
                    position: read.position,
                },
            }),
            Value::String(text) => {
                // Like projected String views, this immutable reference-model
                // backing incurs no language String/Bytes allocation charge.
                let contents = Arc::from(text.as_bytes());
                if bytes {
                    Value::BorrowedSlice(Arc::new(BorrowedSliceValue::whole(
                        place.root.clone(),
                        contents,
                    )))
                } else {
                    Value::BorrowedStr(BorrowedStrValue {
                        invocation_root: place.root.clone().into(),
                        bytes: contents.into(),
                    })
                }
            }
            _ => return Err(Flow::Guard("scoped vector field carrier is unsupported")),
        })
    }
}

#[cfg(test)]
mod tests;
