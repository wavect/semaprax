//! Scoped Vec reads stage a carrier reference before evaluating the index.
use super::*;

/// What the declarations say about one read, found and checked at its first
/// evaluation. They do not change during an evaluation, so later ones need only
/// the checks of the row itself.
pub(super) struct FieldRead<'a> {
    record: hir::DeclarationId,
    /// All fields of the record, in their declared order.
    fields: &'a [hir::ResolvedFieldDeclaration],
    selected: hir::DeclarationId,
    bytes: bool,
}

impl FieldRead<'_> {
    fn is_of(&self, element: &ResolvedType, field: &hir::DeclarationId, bytes: bool) -> bool {
        matches!(element, ResolvedType::Nominal { declaration, arguments }
            if arguments.is_empty() && *declaration == self.record)
            && self.selected == *field
            && self.bytes == bytes
    }
}

impl<'a> Evaluator<'a> {
    /// The facts about a read of `field`, unless this is its first evaluation.
    fn known_field_read(
        &self,
        element: &ResolvedType,
        field: &hir::DeclarationId,
        bytes: bool,
    ) -> Option<&FieldRead<'a>> {
        let address = field as *const hir::DeclarationId as usize;
        let read = self.frame_facts.field_reads.get(&address)?;
        read.is_of(element, field, bytes).then_some(read)
    }

    /// Check a read against the declarations and keep what they say.
    fn check_field_read(
        &self,
        element: &ResolvedType,
        field: &hir::DeclarationId,
        bytes: bool,
    ) -> Option<FieldRead<'a>> {
        let selected = hir::vec_field::field(self.declarations, element, field)
            .filter(|selected| selected.result_type(bytes).is_some())?;
        let ResolvedType::Nominal { declaration, .. } = element else {
            return None;
        };
        Some(FieldRead {
            record: declaration.clone(),
            fields: selected.layout.fields?,
            selected: selected.declaration.id.clone(),
            bytes,
        })
    }
}

impl Evaluator<'_> {
    pub(super) fn evaluate_vec_field(
        &mut self,
        element: &ResolvedType,
        field: &hir::DeclarationId,
        bytes: bool,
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
        let first = if self.known_field_read(element, field, bytes).is_some() {
            None
        } else {
            Some(
                self.check_field_read(element, field, bytes)
                    .ok_or(Flow::Guard("invalid scoped vector field identity"))?,
            )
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
        let authentic = match (&first, row) {
            // The first evaluation asks the declarations about the row too.
            (Some(_), _) => owned_vec::element_value_matches_type(self.declarations, row, element),
            (None, Value::Record(record)) => self
                .known_field_read(element, field, bytes)
                .is_some_and(|read| {
                    owned_vec::record_matches_fields(record, &read.record, read.fields)
                }),
            (None, _) => false,
        };
        if !authentic {
            return Err(Flow::Guard("scoped vector row is unauthenticated"));
        }
        if let Some(first) = first {
            let address = field as *const hir::DeclarationId as usize;
            self.frame_facts.field_reads.insert(address, first);
        }
        let Value::Record(record) = row else {
            return Err(Flow::Guard("scoped vector row is not a record"));
        };
        let value = record
            .fields
            .get(field)
            .ok_or(Flow::Guard("scoped vector field is missing"))?;
        Ok(match value {
            Value::Int(v) => Value::Int(*v),
            Value::Int32(v) => Value::Int32(*v),
            Value::Uint8(v) => Value::Uint8(*v),
            Value::Usize(v) => Value::Usize(*v),
            Value::Char(v) => Value::Char(*v),
            Value::Float32(v) => Value::Float32(*v),
            Value::Float64(v) => Value::Float64(*v),
            Value::Bool(v) => Value::Bool(*v),
            Value::Bytes(v) => Value::BorrowedSlice(self.fused.slice(v, place.root.clone())?),
            Value::String(text) => {
                // Like projected String views, this immutable reference-model
                // backing incurs no language String/Bytes allocation charge.
                let contents = Arc::from(text.as_bytes());
                if bytes {
                    Value::BorrowedSlice(BorrowedSliceValue::whole(place.root.clone(), contents))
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
