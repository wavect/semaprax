//! Two bounded k-way passes over internally ordered edge rows. Scratch is one
//! paid slice heap; output has exact union capacity. No per-ID tree or copy of
//! the input rows is retained. The materializer has no logical-work grant;
//! its enclosing producer's existing work units are unchanged.
use super::*;
use crate::bounded_output::cfg_reservation::CfgReservation;

// Keep the same two-pass tail in both receivers, without an additional
// iterator, call or result carrier at the multi-row frontier.
macro_rules! heap_union {
    ($rows:ident, $count:ident, $payer:ident) => {{
        let mut heap = cfg_directory::vector($count, $payer)?;
        fill(&mut heap, $rows.clone());
        let mut unique = 0;
        let mut previous = None;
        while let Some(id) = next(&mut heap) {
            $payer.reserve(0).map_err(|_| storage::marker())?;
            if previous != Some(id) {
                unique += 1; // At most the entire u16 LoanId domain.
                previous = Some(id);
            }
        }
        let mut output = cfg_directory::vector(unique, $payer)?;
        fill(&mut heap, $rows);
        while let Some(id) = next(&mut heap) {
            $payer.reserve(0).map_err(|_| storage::marker())?;
            if output.last() != Some(&id) {
                // Capacity is the first pass's exact unique count. No growth.
                output.push(id);
            }
        }
        output
    }};
}

pub(crate) fn merge<'a>(
    rows: impl Iterator<Item = &'a [LoanId]> + Clone,
    payer: &CfgReservation,
) -> Result<Vec<LoanId>, Diagnostic> {
    payer.reserve(0).map_err(|_| storage::marker())?;
    // Producer-owned rows are ordered. Preserve the complete previous union
    // behavior for an internally malformed row too, without sorting its input.
    if rows
        .clone()
        .any(|row| row.windows(2).any(|pair| pair[0] > pair[1]))
    {
        let mut values = cfg_directory::Set::new(payer)?;
        for row in rows {
            for id in row {
                cfg_directory::set_insert(&mut values, *id, Some(payer))?;
            }
        }
        return values.into_vec(payer);
    }
    // Pay both actual Vec carriers, even when there are no nonempty rows.
    let count = rows.clone().filter(|row| !row.is_empty()).count();
    if count == 0 {
        return cfg_directory::vector(0, payer);
    }
    Ok(heap_union!(rows, count, payer))
}

// The materializer prepays one bank per direction, even for malformed
// rows. Reuse the old count pass, iterator and current row. The three IDs
// cover initialization, the one-element pattern and the held candidate.
// Six flags cover selection, its tests and the final branch. The candidate
// is never a sentinel: 0 and u16::MAX are both valid payloads.
pub(super) type Selector = ([LoanId; 3], [bool; 6]);

pub(super) fn endpoint<'a>(
    rows: impl Iterator<Item = &'a [LoanId]> + Clone,
    payer: &CfgReservation,
) -> Result<Box<[LoanId]>, Diagnostic> {
    payer.reserve(0).map_err(|_| storage::marker())?;
    // The independent replay above retains its Vec result. Do not select
    // a trivial path before the old malformed-input test.
    if rows
        .clone()
        .any(|row| row.windows(2).any(|pair| pair[0] > pair[1]))
    {
        let mut values = cfg_directory::Set::new(payer)?;
        for row in rows {
            for id in row {
                cfg_directory::set_insert(&mut values, *id, Some(payer))?;
            }
        }
        return compact_ids::from_vec_paid(values.into_vec(payer)?, payer);
    }
    let mut count = 0usize;
    let mut candidate = LoanId(0);
    let mut single = false;
    for row in rows.clone() {
        if !row.is_empty() {
            count += 1;
            if count == 1 {
                if let &[id] = row {
                    candidate = id;
                    single = true;
                }
            }
        }
    }
    if count == 0 {
        payer.array::<LoanId>(0).map_err(|_| storage::marker())?;
        payer.reserve(0).map_err(|_| storage::marker())?;
        return Ok(Box::new([]));
    }
    if count == 1 {
        if single {
            // Reserve the one exact, fallible final buffer. Conversion
            // transfers its backing. An infallible heap Box could abort.
            // Retain the old heap array's owner check and both pass checks.
            payer.reserve(0).map_err(|_| storage::marker())?;
            payer.reserve(0).map_err(|_| storage::marker())?;
            let mut output = cfg_directory::vector(1, payer)?;
            payer.reserve(0).map_err(|_| storage::marker())?;
            output.push(candidate);
            return compact_ids::from_vec_paid(output, payer);
        }
        #[cfg(test)]
        if super::direct_tests::HEAP_ROW.get() {
            return compact_ids::from_vec_paid(heap_union!(rows, count, payer), payer);
        }
        // A single sorted slice is already its own merge cursor. Keep both
        // source passes, reusing fill's row binding and next's ID, with the
        // same unique count, previous ID and fallible output. No extra pass,
        // saved slice, or selector: count and single are still tested once.
        // The removed heap's array check and every per-ID check stay live.
        payer.reserve(0).map_err(|_| storage::marker())?;
        let mut unique = 0;
        let mut previous = None;
        for mut row in rows.clone() {
            while !row.is_empty() {
                let id = row[0];
                row = &row[1..];
                payer.reserve(0).map_err(|_| storage::marker())?;
                if previous != Some(id) {
                    unique += 1;
                    previous = Some(id);
                }
            }
        }
        let mut output = cfg_directory::vector(unique, payer)?;
        for mut row in rows {
            while !row.is_empty() {
                let id = row[0];
                row = &row[1..];
                payer.reserve(0).map_err(|_| storage::marker())?;
                if output.last() != Some(&id) {
                    output.push(id);
                }
            }
        }
        return compact_ids::from_vec_paid(output, payer);
    }
    compact_ids::from_vec_paid(heap_union!(rows, count, payer), payer)
}

fn fill<'a>(heap: &mut Vec<&'a [LoanId]>, rows: impl Iterator<Item = &'a [LoanId]>) {
    debug_assert!(heap.is_empty());
    for row in rows.filter(|row| !row.is_empty()) {
        debug_assert!(row.windows(2).all(|pair| pair[0] <= pair[1]));
        heap.push(row);
        let mut child = heap.len() - 1;
        while child != 0 {
            let parent = (child - 1) / 2;
            if heap[parent][0] <= heap[child][0] {
                break;
            }
            heap.swap(parent, child);
            child = parent;
        }
    }
}
fn next(heap: &mut Vec<&[LoanId]>) -> Option<LoanId> {
    let first = *heap.first()?;
    let id = first[0];
    if first.len() == 1 {
        heap.swap_remove(0);
    } else {
        heap[0] = &first[1..];
    }
    let mut parent = 0usize;
    while let Some(left) = parent.checked_mul(2usize).and_then(|n| n.checked_add(1)) {
        if left >= heap.len() {
            break;
        }
        let right = left + 1;
        let child = if right < heap.len() && heap[right][0] < heap[left][0] {
            right
        } else {
            left
        };
        if heap[parent][0] <= heap[child][0] {
            break;
        }
        heap.swap(parent, child);
        parent = child;
    }
    Some(id)
}
