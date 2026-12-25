//! Stable selected-field comparison; carriers are exchanged without cloning.
use super::*;
impl Evaluator<'_> {
    pub(in crate::interpreter) fn sort_record_vec_by(
        &mut self,
        element: &ResolvedType,
        identity: &str,
        values: Vec<Value>,
    ) -> Result<Value, Flow> {
        let descriptor = crate::vec_ops::sort_keys::replay(self.declarations, element, identity)
            .ok_or(Flow::Guard("forged explicit Vec sort descriptor"))?;
        let mut operands = values.into_iter();
        let (Some(Value::Vec(vector)), None) = (operands.next(), operands.next()) else {
            return Err(Flow::Guard("invalid explicit Vec sort operands"));
        };
        if vector.element != *element
            || vector
                .values
                .iter()
                .any(|value| !element_value_matches_type(self.declarations, value, element))
        {
            return Err(Flow::Guard("forged explicit Vec sort carrier"));
        }
        let mut vector = Arc::try_unwrap(vector)
            .map_err(|_| Flow::Guard("aliased explicit Vec sort carrier"))?;
        for value in &vector.values {
            self.fused.preflight_value(value)?;
        }
        let order = stable_order(vector.values.len(), |a, b| {
            let (Value::Record(left), Value::Record(right)) =
                (&vector.values[a], &vector.values[b])
            else {
                return Err(Flow::Guard("explicit sort element is not a record"));
            };
            for key in &descriptor.keys {
                let a = left
                    .fields
                    .get(&key.field)
                    .ok_or(Flow::Guard("missing explicit sort field"))?;
                let b = right
                    .fields
                    .get(&key.field)
                    .ok_or(Flow::Guard("missing explicit sort field"))?;
                let order = if key.descending {
                    leaf_compare(b, a, &mut self.fused)?
                } else {
                    leaf_compare(a, b, &mut self.fused)?
                };
                if !order.is_eq() {
                    return Ok(order);
                }
            }
            Ok(std::cmp::Ordering::Equal)
        })?;
        rearrange(&mut vector.values, order);
        vector.generation = vector
            .generation
            .checked_add(1)
            .ok_or(Flow::Guard("Vec generation overflowed"))?;
        Ok(Value::Vec(Arc::new(vector)))
    }
}
