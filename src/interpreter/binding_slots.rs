//! Where the live bindings of one call frame are, without hashing.
//!
//! The resolver gives each value identity a 64-bit fingerprint. Its low bits
//! select a cell that holds the binding's position. The binding found there is
//! compared with the identity, so a stale or shared cell costs a scan and
//! never gives a wrong binding.

use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicU32, Ordering};

use super::Value;
use crate::hir::ValueId;

/// Frames up to this size are searched directly and allocate no cells.
const SCANNED: usize = 8;

#[derive(Default)]
pub(super) struct BindingSlots {
    /// Empty, or a power of two of at least twice the bindings seen.
    cells: Vec<AtomicU32>,
}

impl BindingSlots {
    pub(super) fn new(bindings: &[(ValueId, Value)]) -> Self {
        let mut slots = Self::default();
        if bindings.len() > SCANNED {
            slots.rebuild(bindings);
        }
        slots
    }

    /// Record the last binding, which was just pushed.
    pub(super) fn bound(&mut self, bindings: &[(ValueId, Value)]) {
        if bindings.len() <= SCANNED {
            return;
        }
        if bindings.len() * 2 > self.cells.len() {
            self.rebuild(bindings);
        } else if let Some((id, _)) = bindings.last() {
            self.remember(fingerprint(id), bindings.len() - 1);
        }
    }

    pub(super) fn find(&self, bindings: &[(ValueId, Value)], id: &ValueId) -> Option<usize> {
        let wanted = fingerprint(id);
        if !self.cells.is_empty() {
            let index = self.cells[self.cell(wanted)].load(Ordering::Relaxed) as usize;
            if bindings
                .get(index)
                .is_some_and(|(bound, _)| same(bound, id, wanted))
            {
                return Some(index);
            }
        }
        let index = bindings
            .iter()
            .rposition(|(bound, _)| same(bound, id, wanted))?;
        if !self.cells.is_empty() {
            self.remember(wanted, index);
        }
        Some(index)
    }

    fn rebuild(&mut self, bindings: &[(ValueId, Value)]) {
        let length = (bindings.len() * 4).next_power_of_two();
        self.cells = (0..length).map(|_| AtomicU32::new(u32::MAX)).collect();
        for (index, (id, _)) in bindings.iter().enumerate() {
            self.remember(fingerprint(id), index);
        }
    }

    fn remember(&self, fingerprint: u64, index: usize) {
        let index = u32::try_from(index).unwrap_or(u32::MAX);
        self.cells[self.cell(fingerprint)].store(index, Ordering::Relaxed);
    }

    fn cell(&self, fingerprint: u64) -> usize {
        fingerprint as usize & (self.cells.len() - 1)
    }
}

fn same(bound: &ValueId, id: &ValueId, wanted: u64) -> bool {
    fingerprint(bound) == wanted
        && (std::ptr::eq(bound.as_str(), id.as_str()) || bound.as_str() == id.as_str())
}

/// The value that [`ValueId`] passes to a hasher: its stored fingerprint.
fn fingerprint(id: &ValueId) -> u64 {
    struct Stored(u64);
    impl Hasher for Stored {
        fn write(&mut self, bytes: &[u8]) {
            for byte in bytes {
                self.0 = self.0.rotate_left(8) ^ u64::from(*byte);
            }
        }
        fn write_u64(&mut self, value: u64) {
            self.0 = value;
        }
        fn finish(&self) -> u64 {
            self.0
        }
    }
    let mut stored = Stored(0);
    id.hash(&mut stored);
    stored.finish()
}
