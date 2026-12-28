//! Read-only field access never enters the ordinary String-copy evaluator.
use super::*;

/// Resolve the current leaf by its authenticated field IDs. Length
/// inspections use this reference immediately without constructing a view.
pub(super) fn storage<'a>(
    environment: &'a Environment,
    place: &hir::Place,
) -> Result<&'a Value, Flow> {
    let mut value = environment
        .get(&place.root)
        .ok_or(Flow::Guard("unresolved String view root"))?;
    for projection in &place.projections {
        let hir::PlaceProjection::Field(field) = projection else {
            return Err(Flow::Guard("invalid String view projection"));
        };
        let Value::Record(record) = value else {
            return Err(Flow::Guard("String view root is not a live record"));
        };
        value = record
            .fields
            .get(field)
            .ok_or(Flow::Guard("unresolved String view field"))?;
    }
    Ok(value)
}

pub(super) fn read(
    environment: &Environment,
    place: &hir::Place,
    bytes: bool,
) -> Result<Value, Flow> {
    let value = storage(environment, place)?;
    if let Value::CheckedString(text) = value {
        let backing = Utf8Backing::Checked(text.borrow());
        return Ok(if bytes {
            Value::BorrowedSlice(Arc::new(BorrowedSliceValue::from_view(
                place.root.clone().into(),
                backing,
            )))
        } else {
            Value::BorrowedStr(BorrowedStrValue {
                invocation_root: place.root.clone().into(),
                bytes: backing,
            })
        });
    }
    let Value::String(text) = value else {
        return Err(Flow::Guard("String view field is not live String storage"));
    };
    // This Arc is the evaluator's abstract immutable view, not a semantic
    // String allocation: no fresh owner, UTF-8 materialization charge or drop.
    let contents = Arc::from(text.as_bytes());
    Ok(if bytes {
        Value::BorrowedSlice(Arc::new(BorrowedSliceValue::whole(
            place.root.clone(),
            contents,
        )))
    } else {
        Value::BorrowedStr(BorrowedStrValue {
            invocation_root: place.root.clone().into(),
            bytes: contents.into(),
        })
    })
}

#[cfg(test)]
mod tests;
