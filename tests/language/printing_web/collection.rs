//! Ordered checked callbacks over bounded typed vectors (#4157).
use semaprax::{hir, parse, structured_tasks::collection::*};

const SOURCE: &str = include_str!("../../../examples/task-collection.spx");
const LIMITS: Config = Config {
    workers: 4,
    chunk: 2,
    max_steps: 100_000,
};

fn resolved(source: &str) -> hir::ResolvedProgram {
    hir::resolve(&parse(source, "collection.spx").unwrap()).unwrap()
}
fn prepare(program: &hir::ResolvedProgram) -> Collection<'_> {
    Collection::prepare(program, "collection.map", "collection.fold").unwrap()
}
#[test]
fn owned_map_and_left_fold_match_source() {
    let program = resolved(SOURCE);
    let collection = prepare(&program);
    let cancel = Cancellation::new();
    for workers in [1, 2, 4] {
        let config = Config { workers, ..LIMITS };
        for lengths in [&[][..], &[4][..], &[4, 2][..], &[3, 1, 0, 5, 4, 0, 7][..]] {
            let inputs = lengths.iter().map(|n| vec![1u8; *n as usize]).collect();
            let mapped = collection.map(config, inputs, &cancel).unwrap();
            assert_eq!(mapped, lengths);
            let folded = collection
                .fold(0, mapped, config.max_steps, &cancel)
                .unwrap();
            assert_eq!(folded, lengths.iter().fold(0, |acc, n| acc * 10 + n));
        }
    }
    super::default_prints(SOURCE, 42, "");
}

#[test]
fn pure_signatures_bounds_and_cancellation_precede_dispatch() {
    let program = resolved(SOURCE);
    for ids in [
        ("collection.main", "collection.fold"),
        ("collection.map", "collection.map"),
    ] {
        let error = Collection::prepare(&program, ids.0, ids.1).err().unwrap();
        assert_eq!(error[0].code, "SPX-H010");
    }
    let borrowed = resolved(&SOURCE.replace("input: own Bytes", "input: borrow Bytes"));
    assert_eq!(
        Collection::prepare(&borrowed, "collection.map", "collection.fold")
            .err()
            .unwrap()[0]
            .code,
        "SPX-H010"
    );
    let collection = prepare(&program);
    let cancel = Cancellation::new();
    for config in [
        Config { chunk: 0, ..LIMITS },
        Config {
            workers: 5,
            ..LIMITS
        },
        Config {
            max_steps: 0,
            ..LIMITS
        },
    ] {
        assert_eq!(
            collection.map(config, vec![], &cancel),
            Err(Error::Configuration)
        );
    }
    assert_eq!(
        collection.map(LIMITS, vec![vec![]; 257], &cancel),
        Err(Error::Configuration)
    );
    assert_eq!(
        collection.map(LIMITS, vec![vec![0; 65537]], &cancel),
        Err(Error::InputTooLarge)
    );
    cancel.cancel();
    assert_eq!(
        collection.map(LIMITS, vec![vec![]], &cancel),
        Err(Error::Cancelled)
    );
    assert_eq!(
        collection.fold(i64::MAX, vec![1], 1000, &cancel),
        Err(Error::Cancelled)
    );
}

#[test]
fn worker_count_cannot_change_selected_failure_or_reassociate_a_fold() {
    let source = SOURCE.replace("byte_len(view)", "1 / (i64_from_usize(byte_len(view)) - 2)");
    let program = resolved(&source);
    let collection = prepare(&program);
    let cancel = Cancellation::new();
    let mut baseline = None;
    for workers in [1, 2, 4] {
        let config = Config {
            workers,
            chunk: 1,
            ..LIMITS
        };
        let inputs = [4, 2, 2, 0, 2].into_iter().map(|n| vec![0; n]).collect();
        let err = collection.map(config, inputs, &cancel).unwrap_err();
        assert!(
            matches!(
                err,
                Error::Failed {
                    index: 1,
                    failure: Failure::Language(_)
                }
            ),
            "{err:?}"
        );
        assert_eq!(&err, &*baseline.get_or_insert(err.clone()));
    }
    let err = collection
        .fold(0, vec![i64::MAX, 0, -1], LIMITS.max_steps, &cancel)
        .unwrap_err();
    assert!(matches!(
        err,
        Error::Failed {
            index: 1,
            failure: Failure::Language(_)
        }
    ));
    super::default_fails(&source, super::ARITHMETIC, "semaprax.arithmetic.v1 4");
}
