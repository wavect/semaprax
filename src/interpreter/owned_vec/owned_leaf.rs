//! Explicit clone-out and stable whole-carrier ordering for owned leaves.
mod sort_keys;
use super::super::OwnedRecordValue;
use super::*;

impl Evaluator<'_> {
    pub(super) fn clone_owned_vec_element(
        &mut self,
        element: &ResolvedType,
        values: &[Value],
    ) -> Result<Value, Flow> {
        let [Value::Vec(vector), Value::Usize(index)] = values else {
            return Err(Flow::Guard("invalid owned Vec clone operands"));
        };
        if vector.element != *element {
            return Err(Flow::Guard("forged owned Vec element type"));
        }
        let value = usize::try_from(*index)
            .ok()
            .and_then(|index| vector.values.get(index))
            .ok_or_else(|| self.index_failure(*index, vector.values.len()))?;
        if !self.element_is_authentic(element, value) {
            return Err(Flow::Guard("forged owned Vec clone element"));
        }
        let layout = crate::hir::owned_leaf_collection::layout(self.declarations, element)
            .ok_or(Flow::Guard("invalid owned Vec clone layout"))?;
        if let Some(fields) = layout.fields {
            let Value::Record(record) = value else {
                return Err(Flow::Guard("missing owned record"));
            };
            let mut copied = crate::interpreter::FieldMap::with_capacity(fields.len());
            // Declaration order is evaluation order. On a later failure the local
            // map drops every completed clone, leaving the borrowed vector intact.
            for field in fields {
                self.charge()?;
                copied.insert(
                    field.id.clone(),
                    self.clone_owned_vec_leaf(&record.fields[&field.id])?,
                );
            }
            Ok(Value::Record(Arc::new(OwnedRecordValue {
                record: record.record.clone(),
                fields: copied,
            })))
        } else {
            self.clone_owned_vec_leaf(value)
        }
    }
    fn clone_owned_vec_leaf(&mut self, value: &Value) -> Result<Value, Flow> {
        if let Value::Bytes(value) = value {
            if self.partition.is_some() {
                return self.clone_accounted_bytes(value).map(Value::Bytes);
            }
            let length = value.read(&mut self.fused, <[u8]>::len)? as u64;
            let count = self
                .next_byte_allocation
                .checked_add(1)
                .filter(|count| *count <= crate::byte_data_capacity::MAX_BYTES_COPY_SITES);
            let payload = self
                .allocated_byte_payload
                .checked_add(length)
                .filter(|payload| {
                    *payload <= crate::byte_data_capacity::MAX_OWNED_BYTE_PAYLOAD_BYTES
                });
            let (Some(count), Some(payload)) = (count, payload) else {
                return Err(Flow::Failure(normalize_vec(
                    crate::vec_ops::ALLOCATION_FAILURE_CODE,
                )));
            };
            if length > crate::byte_ops::MAX_OWNED_BYTE_VALUE_BYTES {
                return Err(Flow::Failure(normalize_vec(
                    crate::vec_ops::ALLOCATION_FAILURE_CODE,
                )));
            }
            let mut bytes = Vec::new();
            bytes.try_reserve_exact(length as usize).map_err(|_| {
                Flow::Failure(normalize_vec(crate::vec_ops::ALLOCATION_FAILURE_CODE))
            })?;
            value.read(&mut self.fused, |source| bytes.extend_from_slice(source))?;
            self.next_byte_allocation = count;
            self.allocated_byte_payload = payload;
            return Ok(Value::Bytes(super::super::OwnedBytesValue {
                allocation: count,
                bytes: Arc::<[u8]>::from(bytes).into(),
            }));
        }
        if let Value::Vec(row) = value {
            // A row copy keeps its length and capacity. Its elements are scalars,
            // texts, or records of those; an error drops the ones copied before.
            let mut values = Vec::new();
            values.try_reserve_exact(row.capacity).map_err(|_| {
                Flow::Failure(normalize_vec(crate::vec_ops::ALLOCATION_FAILURE_CODE))
            })?;
            for value in &row.values {
                values.push(match value {
                    Value::Record(record)
                        if record
                            .fields
                            .values()
                            .any(|f| matches!(f, Value::String(_))) =>
                    {
                        let mut fields =
                            crate::interpreter::FieldMap::with_capacity(record.fields.len());
                        for (id, value) in record.fields.iter() {
                            fields.insert(id.clone(), self.clone_owned_vec_leaf(value)?);
                        }
                        Value::Record(Arc::new(OwnedRecordValue {
                            record: record.record.clone(),
                            fields,
                        }))
                    }
                    Value::Record(_) => self.clone_value(value)?,
                    Value::String(_) => self.clone_owned_vec_leaf(value)?,
                    value => {
                        super::copy_scalar(value).ok_or(Flow::Guard("forged nested Vec row"))?
                    }
                });
            }
            return Ok(Value::Vec(Arc::new(OwnedVecValue {
                element: row.element.clone(),
                values,
                capacity: row.capacity,
                generation: 1,
            })));
        }
        if let Value::String(value) = value {
            self.charge_utf8_materialization(value.len())?;
            let mut copy = String::new();
            copy.try_reserve_exact(value.len()).map_err(|_| {
                Flow::Failure(normalize_vec(crate::vec_ops::ALLOCATION_FAILURE_CODE))
            })?;
            copy.push_str(value);
            return Ok(Value::String(copy));
        }
        // String copies charge the established UTF-8 materialization budget;
        // scalar copies preserve floating-point bits. Records never reach here.
        self.clone_value(value)
    }
    pub(super) fn sort_owned_vec_elements(
        &mut self,
        element: &ResolvedType,
        values: Vec<Value>,
    ) -> Result<Value, Flow> {
        let mut values = values.into_iter();
        let (Some(Value::Vec(vector)), None) = (values.next(), values.next()) else {
            return Err(Flow::Guard("invalid owned Vec sort operands"));
        };
        let layout = crate::hir::owned_leaf_collection::layout(self.declarations, element)
            .ok_or(Flow::Guard("invalid owned Vec sort layout"))?;
        if vector.element != *element
            || !elements_match_type(self.declarations, &vector.values, element)
        {
            return Err(Flow::Guard("forged owned Vec sort element"));
        }
        let mut vector =
            Arc::try_unwrap(vector).map_err(|_| Flow::Guard("aliased owned Vec sort carrier"))?;
        for value in &vector.values {
            self.fused.preflight_value(value)?;
        }
        let order = stable_order(vector.values.len(), |a, b| {
            let (a, b) = (&vector.values[a], &vector.values[b]);
            compare(a, b, layout.fields, &mut self.fused)
        })?;
        rearrange(&mut vector.values, order);
        vector.generation = vector
            .generation
            .checked_add(1)
            .ok_or(Flow::Guard("owned Vec generation overflowed"))?;
        Ok(Value::Vec(Arc::new(vector)))
    }
}
/// The positions `0..count` in the order of `compare`, equal ones as they
/// stand: a merge sort of positions, so n rows take about n * log2(n)
/// comparisons and no payload is cloned. The first failure ends it.
fn stable_order(
    count: usize,
    mut compare: impl FnMut(usize, usize) -> Result<std::cmp::Ordering, Flow>,
) -> Result<Vec<usize>, Flow> {
    let mut order: Vec<usize> = Vec::new();
    let mut merged: Vec<usize> = Vec::new();
    for positions in [&mut order, &mut merged] {
        positions
            .try_reserve_exact(count)
            .map_err(|_| Flow::Failure(normalize_vec(crate::vec_ops::ALLOCATION_FAILURE_CODE)))?;
    }
    order.extend(0..count);
    let mut width = 1;
    while width < count {
        merged.clear();
        for pair in order.chunks(2 * width) {
            let (mut left, mut right) = pair.split_at(width.min(pair.len()));
            while let (Some((a, after_a)), Some((b, after_b))) =
                (left.split_first(), right.split_first())
            {
                if compare(*b, *a)?.is_lt() {
                    merged.push(*b);
                    right = after_b;
                } else {
                    merged.push(*a);
                    left = after_a;
                }
            }
            merged.extend_from_slice(left);
            merged.extend_from_slice(right);
        }
        std::mem::swap(&mut order, &mut merged);
        width *= 2;
    }
    Ok(order)
}

/// Put `values[order[i]]` at `i`, one exchange for each value that moves.
fn rearrange(values: &mut [Value], mut order: Vec<usize>) {
    for start in 0..order.len() {
        let mut at = start;
        loop {
            let from = std::mem::replace(&mut order[at], at);
            if from == start || from == at {
                break;
            }
            values.swap(at, from);
            at = from;
        }
    }
}

fn leaf_compare(
    a: &Value,
    b: &Value,
    registry: &mut super::super::construction_fusion::Registry<'_>,
) -> Result<std::cmp::Ordering, Flow> {
    Ok(match (a, b) {
        (Value::String(a), Value::String(b)) => a.as_bytes().cmp(b.as_bytes()),
        (Value::Bytes(a), Value::Bytes(b)) => return registry.compare_bytes(a, b),
        _ => super::compare_scalar(a, b),
    })
}
fn compare(
    a: &Value,
    b: &Value,
    fields: Option<&[crate::hir::ResolvedFieldDeclaration]>,
    registry: &mut super::super::construction_fusion::Registry<'_>,
) -> Result<std::cmp::Ordering, Flow> {
    if let Some(fields) = fields {
        let (Value::Record(a), Value::Record(b)) = (a, b) else {
            unreachable!("authenticated record carriers")
        };
        for field in fields {
            let order = leaf_compare(&a.fields[&field.id], &b.fields[&field.id], registry)?;
            if !order.is_eq() {
                return Ok(order);
            }
        }
        Ok(std::cmp::Ordering::Equal)
    } else {
        leaf_compare(a, b, registry)
    }
}

#[cfg(test)]
mod tests;
