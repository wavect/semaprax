//! Random operations against a `BTreeMap`, over many chunk splits and joins.
use super::{Probe, SortedRows, CHUNK};
use std::collections::BTreeMap;
use std::convert::Infallible;

fn next(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

fn check(rows: &SortedRows<(u64, u64)>, expected: &BTreeMap<u64, u64>) {
    assert_eq!(rows.len(), expected.len());
    for (rank, (key, value)) in expected.iter().enumerate() {
        assert_eq!(rows.get(rank), Some(&(*key, *value)));
    }
    assert_eq!(rows.get(expected.len()), None);
    let mut start = 0;
    for (chunk, known) in rows.chunks.iter().zip(&rows.starts) {
        assert_eq!(*known, start);
        assert!(chunk.len() <= CHUNK && (rows.chunks.len() == 1 || !chunk.is_empty()));
        start += chunk.len();
    }
    assert!(rows.chunks.len() <= 5 * rows.len() / CHUNK + 2);
}

/// Grows and shrinks by turns; one operation in four batches runs in key order.
fn agrees(keys: u64, operations: u64, phase: u64) {
    let (mut rows, mut expected) = (SortedRows::new(), BTreeMap::new());
    let (mut state, mut probe, mut ordered) = (0x9E37_79B9_7F4A_7C15, Probe::Middle, 0);
    for turn in 0..operations {
        let draw = next(&mut state);
        let key = if (turn / phase) % 4 == 3 {
            ordered += 1;
            ordered % keys
        } else {
            draw % keys
        };
        let choice = (draw >> 40) % 100;
        let updating = choice
            < if (turn / phase).is_multiple_of(2) {
                70
            } else {
                15
            };
        let first = if updating { probe } else { Probe::Middle };
        let found = rows
            .search(first, |row: &(u64, u64)| {
                Ok::<_, Infallible>(row.0.cmp(&key))
            })
            .unwrap();
        assert_eq!(found.is_ok(), expected.contains_key(&key));
        match found {
            Ok(rank) if updating => {
                rows.get_mut(rank).unwrap().1 = turn;
                expected.insert(key, turn);
            }
            Err(rank) if updating => {
                rows.insert(rank, (key, turn)).unwrap();
                expected.insert(key, turn);
                probe = Probe::after_insert(rank, rows.len());
            }
            Ok(rank) if choice < 85 => {
                assert_eq!(rows.remove(rank), Some((key, expected[&key])));
                expected.remove(&key);
            }
            Ok(rank) => assert_eq!(rows.get(rank), Some(&(key, expected[&key]))),
            Err(_) => {}
        }
        if turn % (operations / 8) == 0 {
            check(&rows, &expected);
        }
    }
    check(&rows, &expected);
    // The same rows from another history are equal.
    let mut packed = SortedRows::new();
    for (key, value) in &expected {
        packed.insert(packed.len(), (*key, *value)).unwrap();
    }
    assert!(rows == packed);
    if packed.len() > 1 {
        packed.remove(1);
        assert!(rows != packed);
    }
}

#[test]
fn chunks_hold_what_a_reference_map_holds() {
    agrees(100, 20_000, 1_000);
    agrees(3_000, 60_000, 6_000);
    agrees(40_000, 120_000, 40_000);
}
