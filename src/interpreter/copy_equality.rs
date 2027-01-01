//! Structural `==` and `!=` over evaluated Copy records and variants.
//!
//! Both operands are complete before this runs and neither is consumed. A
//! field that is no Copy scalar or Copy aggregate yields `None`, the guard of
//! [`super::combine_operands`]: no owned value is compared through its parent.

use super::{combine_operands, BinaryOp, FieldMap, Value};

pub(super) fn compare(op: BinaryOp, left: &Value, right: &Value) -> Option<Value> {
    let equal = equal(left, right)?;
    match op {
        BinaryOp::Eq => Some(Value::Bool(equal)),
        BinaryOp::Ne => Some(Value::Bool(!equal)),
        _ => None,
    }
}

fn equal(left: &Value, right: &Value) -> Option<bool> {
    match (left, right) {
        (Value::Record(left), Value::Record(right)) if left.record == right.record => {
            fields(&left.fields, &right.fields)
        }
        (Value::Variant(left), Value::Variant(right)) if left.variant == right.variant => {
            if left.case != right.case {
                return Some(false);
            }
            fields(&left.fields, &right.fields)
        }
        // A scalar field keeps the exact rule of the scalar operator, so a NaN
        // differs from itself and the two float zeros are equal.
        (
            Value::Int(_)
            | Value::Uint32(_)
            | Value::Int32(_)
            | Value::Uint8(_)
            | Value::Usize(_)
            | Value::Char(_)
            | Value::Float32(_)
            | Value::Float64(_)
            | Value::Bool(_),
            _,
        ) => match combine_operands(BinaryOp::Eq, left, right)?.ok()? {
            Value::Bool(equal) => Some(equal),
            _ => None,
        },
        _ => None,
    }
}

/// Every field is checked, so the answer never hides a field that has no rule.
/// A field comparison has no effect, so its order cannot be observed.
fn fields(left: &FieldMap, right: &FieldMap) -> Option<bool> {
    if left.len() != right.len() {
        return None;
    }
    let mut same = true;
    for (field, value) in left {
        same &= equal(value, right.get(field)?)?;
    }
    Some(same)
}
