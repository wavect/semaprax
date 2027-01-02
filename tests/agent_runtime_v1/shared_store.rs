//! Public contract of the host-injected, in-process shared state store.

use std::sync::Barrier;
use std::thread;

use semaprax::shared_state::{Publication, PublicationFault, Refusal, Session, SharedStore};

const KEY: &[u8] = b"checkpoint";

fn store() -> SharedStore {
    SharedStore::new(4, 16).unwrap()
}

fn writer(store: &SharedStore, key: &[u8]) -> Session {
    store.grant(key, true, true, 16).unwrap()
}

/// Releases both updates together. Nothing before the barrier can panic, so a
/// failing worker cannot leave its peer waiting.
fn race(
    left: (&mut Session, &[u8], Option<&[u8]>, &[u8]),
    right: (&mut Session, &[u8], Option<&[u8]>, &[u8]),
) -> [Result<Publication, Refusal>; 2] {
    let barrier = Barrier::new(2);
    thread::scope(|scope| {
        let workers = [left, right].map(|(session, key, expected, replacement)| {
            let barrier = &barrier;
            scope.spawn(move || {
                barrier.wait();
                session.replace(key, expected, replacement)
            })
        });
        workers.map(|worker| worker.join().unwrap())
    })
}

#[test]
fn two_workers_with_one_expectation_have_exactly_one_winner() {
    for initial in [None, Some(b"old".as_slice())] {
        for _ in 0..64 {
            let store = store();
            let mut left = writer(&store, KEY);
            let mut right = writer(&store, KEY);
            if let Some(value) = initial {
                assert_eq!(left.replace(KEY, None, value), Ok(Publication::Applied));
            }
            // Both workers observe the same state before either may publish.
            let seen_left = left.read(KEY).unwrap();
            let seen_right = right.read(KEY).unwrap();
            assert_eq!(seen_left.as_deref(), initial);
            assert_eq!(seen_right.as_deref(), initial);

            let outcomes = race(
                (&mut left, KEY, seen_left.as_deref(), b"left"),
                (&mut right, KEY, seen_right.as_deref(), b"right"),
            );
            let (winner, loser): (&[u8], &mut Session) = match outcomes {
                [Ok(Publication::Applied), Ok(Publication::Conflict)] => (b"left", &mut right),
                [Ok(Publication::Conflict), Ok(Publication::Applied)] => (b"right", &mut left),
                other => panic!("expected one winner and one conflict, got {other:?}"),
            };

            // The loser sees the winner's value and can update from it.
            let current = loser.read(KEY).unwrap();
            assert_eq!(current.as_deref(), Some(winner));
            assert_eq!(
                loser.replace(KEY, current.as_deref(), b"merged"),
                Ok(Publication::Applied)
            );
        }
    }
}

#[test]
fn concurrent_updates_to_different_keys_do_not_conflict() {
    let store = store();
    let mut left = writer(&store, b"a");
    let mut right = writer(&store, b"b");
    assert_eq!(
        race(
            (&mut left, b"a", None, b"left"),
            (&mut right, b"b", None, b"right"),
        ),
        [Ok(Publication::Applied), Ok(Publication::Applied)]
    );
    assert_eq!(left.read(b"a"), Ok(Some(b"left".to_vec())));
    assert_eq!(right.read(b"b"), Ok(Some(b"right".to_vec())));
}

#[test]
fn stale_expectation_conflicts_and_leaves_the_value_unchanged() {
    let store = store();
    let mut first = writer(&store, KEY);
    let mut second = writer(&store.clone(), KEY);
    assert_eq!(first.replace(KEY, None, b"one"), Ok(Publication::Applied));
    assert_eq!(
        second.replace(KEY, Some(b"one"), b"two"),
        Ok(Publication::Applied)
    );
    for stale in [None, Some(b"one".as_slice()), Some(b"".as_slice())] {
        assert_eq!(
            first.replace(KEY, stale, b"lost"),
            Ok(Publication::Conflict)
        );
        assert_eq!(first.read(KEY), Ok(Some(b"two".to_vec())));
    }
}

#[test]
fn missing_and_empty_are_distinct() {
    let store = store();
    let mut session = writer(&store, KEY);
    assert_eq!(session.read(KEY), Ok(None));
    assert_eq!(
        session.replace(KEY, Some(b""), b"wrong"),
        Ok(Publication::Conflict)
    );
    assert_eq!(session.read(KEY), Ok(None));

    assert_eq!(session.replace(KEY, None, b""), Ok(Publication::Applied));
    assert_eq!(session.read(KEY), Ok(Some(Vec::new())));
    assert_eq!(
        session.replace(KEY, None, b"wrong"),
        Ok(Publication::Conflict)
    );
    assert_eq!(
        session.replace(KEY, Some(b""), b"value"),
        Ok(Publication::Applied)
    );
    assert_eq!(session.read(KEY), Ok(Some(b"value".to_vec())));
}

#[test]
fn separately_created_stores_share_nothing() {
    let mut first = writer(&store(), KEY);
    let mut second = writer(&store(), KEY);
    assert_eq!(first.replace(KEY, None, b"one"), Ok(Publication::Applied));
    assert_eq!(second.read(KEY), Ok(None));
}

#[test]
fn authority_requires_the_matching_flags() {
    let store = store();
    let mut owner = writer(&store, KEY);
    assert_eq!(owner.replace(KEY, None, b"kept"), Ok(Publication::Applied));

    let mut reader = store.grant(KEY, true, false, 8).unwrap();
    assert_eq!(reader.read(KEY), Ok(Some(b"kept".to_vec())));
    let mut write_only = store.grant(KEY, false, true, 8).unwrap();
    assert_eq!(write_only.read(KEY), Err(Refusal::Denied));

    // A conditional update reveals whether the expectation held, so it needs
    // both flags. Matching and stale expectations are refused identically.
    for session in [&mut reader, &mut write_only] {
        for expected in [None, Some(b"kept".as_slice())] {
            assert_eq!(
                session.replace(KEY, expected, b"lost"),
                Err(Refusal::Denied)
            );
        }
    }
    assert_eq!(owner.read(KEY), Ok(Some(b"kept".to_vec())));
}

#[test]
fn out_of_scope_keys_are_denied_without_revealing_presence() {
    let store = store();
    let mut owner = writer(&store, b"other");
    assert_eq!(
        owner.replace(b"other", None, b"private"),
        Ok(Publication::Applied)
    );

    let mut session = store.grant(KEY, true, true, 1).unwrap();
    // Present, absent, prefix, extension and malformed keys look the same.
    let long = [b'x'; 129];
    for key in [
        b"other".as_slice(),
        b"absent",
        b"check",
        b"checkpoint/child",
        b"",
        &long,
    ] {
        assert_eq!(session.read(key), Err(Refusal::Denied));
        assert_eq!(session.replace(key, None, b"x"), Err(Refusal::Denied));
        // Authority is decided before the replacement's size is considered.
        assert_eq!(session.replace(key, None, &[0; 17]), Err(Refusal::Denied));
    }
    assert_eq!(owner.read(b"other"), Ok(Some(b"private".to_vec())));
    // Refused calls were never admitted, so the single operation remains.
    assert_eq!(session.read(KEY), Ok(None));
}

#[test]
fn store_and_grant_bounds_are_enforced() {
    for (keys, bytes) in [(1, 1), (4096, 1024)] {
        assert!(SharedStore::new(keys, bytes).is_ok());
    }
    for (keys, bytes) in [(0, 1), (4097, 1), (1, 0), (1, 1025)] {
        assert!(SharedStore::new(keys, bytes).is_err(), "{keys} {bytes}");
    }

    let store = store();
    for length in [1, 128] {
        assert!(store.grant(&vec![0xff; length], true, true, 1).is_ok());
    }
    for length in [0, 129] {
        assert!(store.grant(&vec![0xff; length], true, true, 1).is_err());
    }
}

#[test]
fn oversized_replacement_is_refused_without_changing_the_value() {
    let store = store();
    let mut session = writer(&store, KEY);
    assert_eq!(session.replace(KEY, None, &[1; 17]), Err(Refusal::Limit));
    assert_eq!(session.read(KEY), Ok(None));
    assert_eq!(
        session.replace(KEY, None, &[1; 16]),
        Ok(Publication::Applied)
    );
    assert_eq!(
        session.replace(KEY, Some(&[1; 16]), &[2; 17]),
        Err(Refusal::Limit)
    );
    assert_eq!(session.read(KEY), Ok(Some(vec![1; 16])));
}

#[test]
fn full_store_rejects_new_keys_but_updates_existing_ones() {
    let store = SharedStore::new(1, 16).unwrap();
    let mut existing = writer(&store, b"a");
    let mut extra = writer(&store, b"b");
    assert_eq!(
        existing.replace(b"a", None, b"one"),
        Ok(Publication::Applied)
    );
    assert_eq!(
        extra.replace(b"b", None, b"new"),
        Ok(Publication::NotPublished)
    );
    assert_eq!(extra.read(b"b"), Ok(None));
    assert_eq!(
        extra.replace(b"b", Some(b"old"), b"new"),
        Ok(Publication::Conflict)
    );
    assert_eq!(
        existing.replace(b"a", Some(b"one"), b"two"),
        Ok(Publication::Applied)
    );
    assert_eq!(existing.read(b"a"), Ok(Some(b"two".to_vec())));
}

#[test]
fn every_admitted_operation_is_charged_to_its_own_session() {
    let store = store();
    let mut limited = store.grant(KEY, true, true, 5).unwrap();
    let mut observer = writer(&store, KEY);

    assert_eq!(limited.read(KEY), Ok(None));
    assert_eq!(
        limited.replace(KEY, Some(b"stale"), b"x"),
        Ok(Publication::Conflict)
    );
    store.inject_next(PublicationFault::BeforePublish).unwrap();
    assert_eq!(
        limited.replace(KEY, None, b"x"),
        Ok(Publication::NotPublished)
    );
    store.inject_next(PublicationFault::AfterPublish).unwrap();
    assert_eq!(limited.replace(KEY, None, b"x"), Ok(Publication::Uncertain));
    assert_eq!(
        limited.replace(KEY, Some(b"x"), b"y"),
        Ok(Publication::Applied)
    );

    // All five outcomes were charged, and exhaustion is sticky.
    for _ in 0..2 {
        assert_eq!(limited.read(KEY), Err(Refusal::Limit));
        assert_eq!(limited.replace(KEY, Some(b"y"), b"z"), Err(Refusal::Limit));
    }
    assert_eq!(observer.read(KEY), Ok(Some(b"y".to_vec())));
}

#[test]
fn fault_before_publication_changes_nothing_and_fires_once() {
    let store = store();
    let mut session = writer(&store, KEY);
    store.inject_next(PublicationFault::BeforePublish).unwrap();
    assert_eq!(
        session.replace(KEY, None, b"one"),
        Ok(Publication::NotPublished)
    );
    assert_eq!(session.read(KEY), Ok(None));
    assert_eq!(session.replace(KEY, None, b"one"), Ok(Publication::Applied));
}

#[test]
fn fault_after_publication_is_uncertain_and_not_retried() {
    let store = store();
    let mut session = writer(&store, KEY);
    let mut observer = writer(&store, KEY);
    store.inject_next(PublicationFault::AfterPublish).unwrap();
    assert_eq!(
        session.replace(KEY, None, b"one"),
        Ok(Publication::Uncertain)
    );
    // The commit is visible to others; blindly repeating the update conflicts.
    assert_eq!(observer.read(KEY), Ok(Some(b"one".to_vec())));
    assert_eq!(
        session.replace(KEY, None, b"one"),
        Ok(Publication::Conflict)
    );
    assert_eq!(
        session.replace(KEY, Some(b"one"), b"two"),
        Ok(Publication::Applied)
    );
}

#[test]
fn fault_waits_for_an_update_that_could_publish() {
    let store = SharedStore::new(1, 16).unwrap();
    let mut existing = writer(&store, b"a");
    let mut extra = writer(&store, b"b");
    assert_eq!(
        existing.replace(b"a", None, b"one"),
        Ok(Publication::Applied)
    );
    store.inject_next(PublicationFault::AfterPublish).unwrap();

    // Reads, refusals, conflicts and lack of capacity leave the fault armed.
    assert_eq!(existing.read(b"a"), Ok(Some(b"one".to_vec())));
    assert_eq!(existing.replace(b"b", None, b"x"), Err(Refusal::Denied));
    assert_eq!(
        existing.replace(b"a", None, b"x"),
        Ok(Publication::Conflict)
    );
    assert_eq!(
        extra.replace(b"b", None, b"x"),
        Ok(Publication::NotPublished)
    );

    assert_eq!(
        existing.replace(b"a", Some(b"one"), b"two"),
        Ok(Publication::Uncertain)
    );
    assert_eq!(existing.read(b"a"), Ok(Some(b"two".to_vec())));
}
