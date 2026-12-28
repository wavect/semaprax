//! Owned Bounded Byte Buffer v1 evaluation.
//!
//! `bytes_zeroed` is the only allocating step. It charges the same site count
//! and payload sum as `bytes_copy`, because the verified profile counts one
//! owned byte allocation family rather than two. `bytes_set` charges nothing:
//! it receives the single live owner, stores one byte, and returns that same
//! logical allocation identity, so a fill can never grow the accounting or
//! create a second owner.

use std::sync::Arc;

use crate::conformance::{NormalizedStatus, Retryability, StatusClass};

use super::{Evaluator, Flow, OwnedBytesValue, Value};

/// The single Owned Bounded Byte Buffer v1 runtime failure. A computed
/// `bytes_set` index at or above the transferred buffer's length selects this
/// status before the store, so the buffer is never partially written.
pub(super) fn normalize_byte_buffer(code: u32) -> NormalizedStatus {
    NormalizedStatus::try_new(
        crate::byte_ops::SET_STATUS_DOMAIN,
        code,
        StatusClass::Adapter,
        Retryability::Known(false),
    )
    .expect("compiler-owned owned byte buffer status table is valid")
}

/// A length over the bound of the allocation, before anything is allocated.
pub(super) fn capacity_exceeded() -> NormalizedStatus {
    normalize_byte_buffer(crate::byte_ops::CAPACITY_EXCEEDED_CODE)
}

/// Charge one allocation site and return the zeroed buffer it allocates.
pub(super) fn zeroed(
    capacity: u64,
    next_byte_allocation: &mut u32,
    allocated_byte_payload: &mut u64,
) -> Result<OwnedBytesValue, Flow> {
    zeroed_with(
        capacity,
        next_byte_allocation,
        allocated_byte_payload,
        Vec::try_reserve_exact,
    )
}

fn zeroed_with(
    capacity: u64,
    next_byte_allocation: &mut u32,
    allocated_byte_payload: &mut u64,
    reserve: impl FnOnce(&mut Vec<u8>, usize) -> Result<(), std::collections::TryReserveError>,
) -> Result<OwnedBytesValue, Flow> {
    if capacity > crate::byte_ops::MAX_BUFFER_CAPACITY_BYTES {
        return Err(Flow::Guard(
            "owned byte buffer capacity exceeds the verified profile limit",
        ));
    }
    let length = usize::try_from(capacity)
        .map_err(|_| Flow::Guard("owned byte buffer capacity does not fit usize"))?;
    let next_count = next_byte_allocation
        .checked_add(1)
        .ok_or(Flow::Guard("owned byte allocation count overflowed"))?;
    if next_count > crate::byte_data_capacity::MAX_BYTES_COPY_SITES {
        return Err(Flow::Guard(
            "owned byte allocation count exceeds verified capacity",
        ));
    }
    let next_payload = allocated_byte_payload
        .checked_add(capacity)
        .ok_or(Flow::Guard("owned byte payload accounting overflowed"))?;
    if next_payload > crate::byte_data_capacity::MAX_OWNED_BYTE_PAYLOAD_BYTES {
        return Err(Flow::Guard("owned byte payload exceeds verified capacity"));
    }
    // Keep verifier limits ahead of the physical request. Reserve the zeroed
    // staging buffer before publishing either counter. The shared slice still
    // has a separate, infallible Arc allocation on our supported Rust version.
    let mut staged = Vec::new();
    reserve(&mut staged, length).map_err(|_| super::string_operations::no_memory())?;
    staged.resize(length, 0);
    let bytes = Arc::<[u8]>::from(staged.as_slice()).into();
    *next_byte_allocation = next_count;
    *allocated_byte_payload = next_payload;
    Ok(OwnedBytesValue {
        allocation: next_count,
        bytes,
    })
}

/// Store one byte into the transferred owner and hand that owner back.
///
/// The element index is any admitted `usize` expression, so the bound is
/// checked here rather than assumed. An index at or above the transferred
/// buffer's length selects the single `semaprax.byte-buffer.v1` failure before
/// any byte is written, which is the same predicate and the same normalized
/// status the native and Core-Wasm backends select.
pub(super) fn set(
    mut buffer: OwnedBytesValue,
    index: u64,
    byte: u8,
) -> Result<OwnedBytesValue, Flow> {
    let Some(slot) = usize::try_from(index)
        .ok()
        .filter(|slot| *slot < buffer.bytes.len())
    else {
        return Err(Flow::Failure(normalize_byte_buffer(
            crate::byte_ops::SET_INDEX_OUT_OF_BOUNDS_CODE,
        )));
    };
    let filled = buffer.bytes.write_bytes();
    filled[slot] = byte;
    Ok(buffer)
}

/// Store five consecutive bytes after one all-or-nothing bounds preflight.
///
/// The preflight deliberately happens before cloning or writing, so this is
/// observationally the same as five successful `bytes_set` calls while a
/// failed store selects the existing operation status without publishing a
/// partially updated owner.
pub(super) fn set5(
    mut buffer: OwnedBytesValue,
    index: u64,
    bytes: [u8; 5],
) -> Result<OwnedBytesValue, Flow> {
    let Some(slot) = usize::try_from(index).ok().filter(|slot| {
        buffer
            .bytes
            .len()
            .checked_sub(*slot)
            .is_some_and(|remaining| remaining >= 5)
    }) else {
        return Err(Flow::Failure(normalize_byte_buffer(
            crate::byte_ops::SET_INDEX_OUT_OF_BOUNDS_CODE,
        )));
    };
    let filled = buffer.bytes.write_bytes();
    filled[slot..slot + 5].copy_from_slice(&bytes);
    Ok(buffer)
}

/// Store either one supplied byte or five ordered bytes read from a borrowed
/// slice. The selector's high bit chooses the wide path; its remaining bits
/// give the source offset. The wide source read is total: each missing source
/// position supplies zero after the destination interval has been preflighted.
pub(super) fn set1_or5(
    mut buffer: OwnedBytesValue,
    index: u64,
    one: u8,
    source: &[u8],
    selector: u64,
) -> Result<OwnedBytesValue, Flow> {
    let wide = selector & crate::byte_ops::SET1_OR5_WIDE_TAG != 0;
    let source_start = selector & !crate::byte_ops::SET1_OR5_WIDE_TAG;
    let width = if wide { 5 } else { 1 };
    let Some(slot) = usize::try_from(index).ok().filter(|slot| {
        buffer
            .bytes
            .len()
            .checked_sub(*slot)
            .is_some_and(|remaining| remaining >= width)
    }) else {
        return Err(Flow::Failure(normalize_byte_buffer(
            crate::byte_ops::SET_INDEX_OUT_OF_BOUNDS_CODE,
        )));
    };
    let filled = buffer.bytes.write_bytes();
    if wide {
        let start = usize::try_from(source_start).ok();
        for offset in 0..5 {
            filled[slot + offset] = start
                .and_then(|start| start.checked_add(offset))
                .and_then(|source_index| source.get(source_index))
                .copied()
                .unwrap_or(0);
        }
    } else {
        filled[slot] = one;
    }
    Ok(buffer)
}

/// Tagged source store. The copy branch preflights its complete six- or
/// forty-eight-byte destination interval before the owner is moved.
pub(super) fn set1_or6_or48(
    mut buffer: OwnedBytesValue,
    index: u64,
    one: u8,
    source: &[u8],
    selector: u64,
) -> Result<OwnedBytesValue, Flow> {
    let copy = selector & crate::byte_ops::SET1_OR6_OR48_COPY_TAG != 0;
    let wide48 = selector & crate::byte_ops::SET1_OR6_OR48_WIDE48_TAG != 0;
    let source_start = selector & crate::byte_ops::SET1_OR6_OR48_OFFSET_MASK;
    let width = if copy {
        if wide48 {
            48
        } else {
            6
        }
    } else {
        1
    };
    let Some(slot) = usize::try_from(index).ok().filter(|slot| {
        buffer
            .bytes
            .len()
            .checked_sub(*slot)
            .is_some_and(|remaining| remaining >= width)
    }) else {
        return Err(Flow::Failure(normalize_byte_buffer(
            crate::byte_ops::SET_INDEX_OUT_OF_BOUNDS_CODE,
        )));
    };
    let filled = buffer.bytes.write_bytes();
    if copy {
        let start = usize::try_from(source_start).ok();
        for offset in 0..width {
            filled[slot + offset] = start
                .and_then(|start| start.checked_add(offset))
                .and_then(|at| source.get(at))
                .copied()
                .unwrap_or(0);
        }
    } else {
        filled[slot] = one;
    }
    Ok(buffer)
}

/// Evaluate one compiler-owned owned-buffer operation after the caller has
/// evaluated every operand from left to right.
impl Evaluator<'_> {
    pub(super) fn evaluate_owned_buffer_operation(
        &mut self,
        expression: &crate::hir::ResolvedExpr,
        op: crate::byte_ops::ByteOp,
        mut values: Vec<Value>,
    ) -> Result<Value, Flow> {
        if self.partition.is_none() {
            if let (crate::byte_ops::ByteOp::Zeroed, [Value::Usize(capacity)]) =
                (op, values.as_slice())
            {
                if let Some(owner) = self.fused.produce(
                    expression,
                    *capacity,
                    &mut self.next_byte_allocation,
                    &mut self.allocated_byte_payload,
                )? {
                    return Ok(Value::Bytes(owner));
                }
            }
        }
        // Remove the transferred owner only after all operands have evaluated.
        // No extra strong reference is retained on the unique store path.
        let owner = if !matches!(
            op,
            crate::byte_ops::ByteOp::Zeroed | crate::byte_ops::ByteOp::ZeroedBounded
        ) {
            match values.first_mut() {
                Some(value @ Value::Bytes(_)) => Some(std::mem::replace(value, Value::Moved)),
                _ => None,
            }
        } else {
            None
        };
        if let Some(Value::Bytes(buffer)) = owner.as_ref() {
            if self.partition.is_some() {
                // Interior children require their actual loan/root store adapter;
                // no ordinary raw-slice store may receive a private receipt.
                self.preflight_accounted_store(buffer)?;
            }
            if matches!(buffer.bytes, super::construction_fusion::Backing::Leased(_)) {
                let mut buffer = take_buffer(owner)?;
                let mut staged = [0u8; 48];
                let (index, width) = match (op, values.as_slice()) {
                    (
                        crate::byte_ops::ByteOp::Set,
                        [Value::Moved, Value::Usize(index), Value::Uint8(byte)],
                    ) => {
                        staged[0] = *byte;
                        (*index, 1)
                    }
                    (
                        crate::byte_ops::ByteOp::Set5,
                        [Value::Moved, Value::Usize(index), Value::Uint8(a), Value::Uint8(b), Value::Uint8(c), Value::Uint8(d), Value::Uint8(e)],
                    ) => {
                        staged[..5].copy_from_slice(&[*a, *b, *c, *d, *e]);
                        (*index, 5)
                    }
                    (
                        kind,
                        [Value::Moved, Value::Usize(index), Value::Uint8(one), Value::BorrowedSlice(source), Value::Usize(selector)],
                    ) if matches!(
                        kind,
                        crate::byte_ops::ByteOp::Set1Or5 | crate::byte_ops::ByteOp::Set1Or6Or48
                    ) =>
                    {
                        let (copy, width, offset) = if kind == crate::byte_ops::ByteOp::Set1Or5 {
                            let copy = selector & crate::byte_ops::SET1_OR5_WIDE_TAG != 0;
                            (
                                copy,
                                if copy { 5 } else { 1 },
                                selector & !crate::byte_ops::SET1_OR5_WIDE_TAG,
                            )
                        } else {
                            let copy = selector & crate::byte_ops::SET1_OR6_OR48_COPY_TAG != 0;
                            (
                                copy,
                                if copy {
                                    if selector & crate::byte_ops::SET1_OR6_OR48_WIDE48_TAG != 0 {
                                        48
                                    } else {
                                        6
                                    }
                                } else {
                                    1
                                },
                                selector & crate::byte_ops::SET1_OR6_OR48_OFFSET_MASK,
                            )
                        };
                        staged[0] = *one;
                        if copy {
                            source.read(&mut self.fused, |bytes| {
                                for (at, byte) in staged[..width].iter_mut().enumerate() {
                                    *byte = usize::try_from(offset)
                                        .ok()
                                        .and_then(|start| start.checked_add(at))
                                        .and_then(|at| bytes.get(at))
                                        .copied()
                                        .unwrap_or(0);
                                }
                            })?;
                        }
                        (*index, width)
                    }
                    _ => return Err(Flow::Guard("ill-typed leased byte store")),
                };
                let super::construction_fusion::Backing::Leased(lease) = &mut buffer.bytes else {
                    unreachable!()
                };
                let length = self.fused.len(lease)?;
                let index = usize::try_from(index)
                    .ok()
                    .filter(|index| length.checked_sub(*index).is_some_and(|left| left >= width))
                    .ok_or_else(|| {
                        self.note_operands(format!("index {index}, length {length}"));
                        Flow::Failure(normalize_byte_buffer(
                            crate::byte_ops::SET_INDEX_OUT_OF_BOUNDS_CODE,
                        ))
                    })?;
                self.fused.store(lease, index, &staged[..width])?;
                return Ok(Value::Bytes(buffer));
            }
        }
        match (op, values.as_slice()) {
            (
                crate::byte_ops::ByteOp::ZeroedBounded,
                [Value::Usize(requested), Value::Usize(bound)],
            ) => {
                if requested > bound {
                    self.note_operands(format!("capacity {requested}, bound {bound}"));
                    return Err(Flow::Failure(capacity_exceeded()));
                }
                self.zeroed_bytes(*requested).map(Value::Bytes)
            }
            (crate::byte_ops::ByteOp::Zeroed, [Value::Usize(capacity)]) => {
                self.zeroed_bytes(*capacity).map(Value::Bytes)
            }
            (
                crate::byte_ops::ByteOp::Set,
                [Value::Moved, Value::Usize(index), Value::Uint8(byte)],
            ) => self.byte_store(owner, *index, |buffer| set(buffer, *index, *byte)),
            (
                crate::byte_ops::ByteOp::Set5,
                [Value::Moved, Value::Usize(index), Value::Uint8(first), Value::Uint8(second), Value::Uint8(third), Value::Uint8(fourth), Value::Uint8(fifth)],
            ) => self.byte_store(owner, *index, |buffer| {
                set5(buffer, *index, [*first, *second, *third, *fourth, *fifth])
            }),
            (
                crate::byte_ops::ByteOp::Set1Or5,
                [Value::Moved, Value::Usize(index), Value::Uint8(one), Value::BorrowedSlice(source), Value::Usize(selector)],
            ) => self.byte_store(owner, *index, |buffer| {
                set1_or5(buffer, *index, *one, source.bytes(), *selector)
            }),
            (
                crate::byte_ops::ByteOp::Set1Or6Or48,
                [Value::Moved, Value::Usize(index), Value::Uint8(one), Value::BorrowedSlice(source), Value::Usize(selector)],
            ) => self.byte_store(owner, *index, |buffer| {
                set1_or6_or48(buffer, *index, *one, source.bytes(), *selector)
            }),
            _ => Err(Flow::Guard("ill-typed borrowed byte operation operand")),
        }
    }

    /// Run one store; a refused one reports its index and the buffer length.
    fn byte_store(
        &mut self,
        owner: Option<Value>,
        index: u64,
        store: impl FnOnce(OwnedBytesValue) -> Result<OwnedBytesValue, Flow>,
    ) -> Result<Value, Flow> {
        let buffer = take_buffer(owner)?;
        let length = buffer.bytes.len();
        let outcome = store(buffer);
        if matches!(outcome, Err(Flow::Failure(_))) {
            self.note_operands(format!("index {index}, length {length}"));
        }
        outcome.map(Value::Bytes)
    }
}

fn take_buffer(owner: Option<Value>) -> Result<OwnedBytesValue, Flow> {
    match owner {
        Some(Value::Bytes(buffer)) => Ok(buffer),
        _ => Err(Flow::Guard(
            "owned buffer operation lost its transferred owner",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buffer(capacity: usize) -> OwnedBytesValue {
        OwnedBytesValue {
            allocation: 1,
            bytes: Arc::<[u8]>::from(vec![0; capacity]).into(),
        }
    }

    #[test]
    fn zeroed_staging_failure_keeps_the_allocation_identity_and_budget() {
        let (mut sites, mut payload) = (2, 9);
        let refused = zeroed_with(8, &mut sites, &mut payload, |bytes, length| {
            assert_eq!(length, 8);
            // Capacity overflow is a real TryReserveError without a host request.
            bytes.try_reserve_exact(usize::MAX)
        });
        let Err(Flow::Failure(status)) = refused else {
            panic!("a refused staging request must select the allocation status");
        };
        assert_eq!(status.domain_id(), "semaprax.allocation.v1");
        assert_eq!(status.code(), 1);
        assert_eq!((sites, payload), (2, 9));

        let owner = zeroed(8, &mut sites, &mut payload).unwrap();
        assert_eq!(owner.allocation, 3);
        assert_eq!(&owner.bytes[..], &[0; 8]);
        assert_eq!((sites, payload), (3, 17));
    }

    #[test]
    fn zeroed_logical_refusals_precede_host_requests() {
        use crate::byte_data_capacity::{MAX_BYTES_COPY_SITES, MAX_OWNED_BYTE_PAYLOAD_BYTES};
        for (capacity, count, bytes) in [
            (crate::byte_ops::MAX_BUFFER_CAPACITY_BYTES + 1, 0, 0),
            (1, MAX_BYTES_COPY_SITES, 0),
            (1, 0, MAX_OWNED_BYTE_PAYLOAD_BYTES),
        ] {
            let (mut sites, mut payload) = (count, bytes);
            let result = zeroed_with(capacity, &mut sites, &mut payload, |_, _| {
                panic!("an inadmissible request reached the allocator")
            });
            assert!(matches!(result, Err(Flow::Guard(_))));
            assert_eq!((sites, payload), (count, bytes));
        }
    }

    #[test]
    fn sg05_unique_stores_retain_backing_allocation_at_every_capacity() {
        for capacity in [1, 4096, 65536, 131072] {
            let mut owner = buffer(capacity);
            let pointer = owner.bytes.as_ptr();
            for byte in 0..64 {
                owner = set(owner, 0, byte).unwrap();
                assert_eq!(owner.bytes.as_ptr(), pointer);
                assert_eq!(owner.allocation, 1);
            }
            assert_eq!(owner.bytes[0], 63);
        }
        assert!(matches!(set(buffer(0), 0, 1), Err(Flow::Failure(_))));
        assert!(matches!(set(buffer(1), u64::MAX, 1), Err(Flow::Failure(_))));
    }

    #[test]
    fn sg05_wide_and_tagged_stores_preserve_unique_backing_and_shared_snapshots() {
        let mut owner = buffer(64);
        let pointer = owner.bytes.as_ptr();
        owner = set5(owner, 0, [1, 2, 3, 4, 5]).unwrap();
        owner = set1_or5(owner, 5, 0, &[6; 5], crate::byte_ops::SET1_OR5_WIDE_TAG).unwrap();
        owner = set1_or6_or48(
            owner,
            10,
            0,
            &[7; 48],
            crate::byte_ops::SET1_OR6_OR48_COPY_TAG | crate::byte_ops::SET1_OR6_OR48_WIDE48_TAG,
        )
        .unwrap();
        assert_eq!(owner.bytes.as_ptr(), pointer);
        assert_eq!(&owner.bytes[..5], &[1, 2, 3, 4, 5]);
        assert_eq!(&owner.bytes[5..10], &[6; 5]);
        assert_eq!(&owner.bytes[10..58], &[7; 48]);
        let snapshot = owner.bytes.borrow_alias().unwrap();
        owner = set(owner, 0, 99).unwrap();
        assert_eq!(snapshot[0], 1);
        assert_eq!(owner.bytes[0], 99);
        assert_ne!(owner.bytes.as_ptr(), snapshot.as_ptr());
        let snapshot = owner.bytes.borrow_alias().unwrap();
        assert!(matches!(set5(owner, 63, [0; 5]), Err(Flow::Failure(_))));
        assert_eq!(snapshot[63], 0);
    }
}
