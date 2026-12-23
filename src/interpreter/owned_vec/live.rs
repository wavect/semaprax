//! The number of vectors a run holds at once, which native storage bounds.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use super::{normalize_vec, Flow, OwnedVecValue, Value};
use crate::vec_ops::{ALLOCATION_FAILURE_CODE, MAX_LIVE};

/// The count of one run.
#[derive(Clone, Default)]
pub(in crate::interpreter) struct LiveVectors(Arc<AtomicUsize>);

/// One vector's place in the count, given back when the vector goes.
#[derive(Debug)]
pub(in crate::interpreter) struct Place(Arc<AtomicUsize>);

impl PartialEq for Place {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl LiveVectors {
    pub(super) fn place(&self) -> Result<Place, Flow> {
        self.0
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |live| {
                (live < MAX_LIVE).then_some(live + 1)
            })
            .map_err(|_| Flow::Failure(normalize_vec(ALLOCATION_FAILURE_CODE)))?;
        Ok(Place(Arc::clone(&self.0)))
    }

    /// A row that leaves its vector takes a place, if `value` is one.
    pub(in crate::interpreter) fn take_out(&self, value: Value) -> Result<Value, Flow> {
        settle(value, || self.place().map(Some))
    }
}

/// A row stored in another vector has no place of its own.
pub(super) fn store(value: Value) -> Result<Value, Flow> {
    settle(value, || Ok(None))
}

fn settle(
    value: Value,
    place: impl FnOnce() -> Result<Option<Place>, Flow>,
) -> Result<Value, Flow> {
    let Value::Vec(row) = value else {
        return Ok(value);
    };
    let row = Arc::try_unwrap(row).map_err(|_| Flow::Guard("aliased nested Vec row"))?;
    Ok(Value::Vec(Arc::new(OwnedVecValue {
        place: place()?,
        ..row
    })))
}
