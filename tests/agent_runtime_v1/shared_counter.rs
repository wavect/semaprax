//! End-to-end checks for the checked conditional update and its host.
#[path = "../../examples/shared-counter/driver.rs"]
mod driver;

use driver::{increment_from, KEY};
use semaprax::hir::{self, ResolvedProgram};
use semaprax::shared_state::{
    Publication, PublicationFault, Refusal, Session, Settlement, SharedStore,
};

const SOURCE: &str = include_str!("../../examples/shared-counter/counter.spx");

fn resolve(source: &str) -> ResolvedProgram {
    hir::resolve(&semaprax::check(source, "counter.spx").unwrap()).unwrap()
}

fn worker(store: &SharedStore) -> Session {
    store.grant(KEY, true, true, 32).unwrap()
}

fn settled(publication: Publication, value: i64) -> Settlement {
    Settlement {
        publication,
        source_result: Ok(value),
    }
}

#[test]
fn graph_carries_owned_request_and_stable_field_identities() {
    let checked = semaprax::check(SOURCE, "counter.spx").unwrap();
    let graph: serde_json::Value =
        serde_json::from_str(&semaprax::graph::to_json(&checked).unwrap()).unwrap();
    let entry = graph["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == "counter.increment")
        .unwrap();
    let site = &entry["body"]["statements"][0]["value"];
    assert_eq!(site["kind"], "yield");
    assert_eq!(site["request"]["record"], "shared.replace");
    assert_eq!(site["request"]["ownership_mode"], "own");
    let fields = site["request"]["fields"].as_array().unwrap();
    assert_eq!(
        fields
            .iter()
            .map(|field| field["field"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "shared.replace.key",
            "shared.replace.present",
            "shared.replace.expected",
            "shared.replace.replacement"
        ]
    );
}

#[test]
fn two_checked_workers_each_increment_once_even_with_a_stale_snapshot() {
    let store = SharedStore::new(1, 1).unwrap();
    let mut sessions = [worker(&store), worker(&store)];
    // Force both to start with the same observation on every round. Exactly
    // one request can publish against it. The loser must read before retrying.
    for round in 0..8 {
        let snapshots = sessions
            .each_mut()
            .map(|session| session.read(KEY).unwrap());
        assert_eq!(snapshots[0], snapshots[1]);
        let mut results = std::thread::scope(|scope| {
            let jobs: Vec<_> = sessions
                .iter_mut()
                .zip(snapshots)
                .map(|(session, snapshot)| {
                    scope.spawn(move || {
                        let program = resolve(SOURCE);
                        increment_from(session, &program, snapshot, 1).unwrap()
                    })
                })
                .collect();
            jobs.into_iter()
                .map(|job| job.join().unwrap())
                .collect::<Vec<_>>()
        });
        results.sort_by_key(|(_, attempts)| *attempts);
        assert_eq!(
            results,
            [
                (settled(Publication::Applied, 0), 1),
                (settled(Publication::Applied, 0), 2)
            ]
        );
        assert_eq!(
            worker(&store).read(KEY).unwrap(),
            Some(vec![2 * (round + 1)])
        );
    }
}

#[test]
fn conflict_exhaustion_and_both_faults_stop_the_driver() {
    let program = resolve(SOURCE);
    let store = SharedStore::new(1, 1).unwrap();
    let mut session = worker(&store);
    assert_eq!(
        increment_from(&mut session, &program, None, 0),
        Ok((settled(Publication::Applied, 0), 1))
    );
    assert_eq!(
        increment_from(&mut session, &program, None, 0),
        Ok((settled(Publication::Conflict, 1), 1))
    );
    for (fault, outcome, value) in [
        (
            PublicationFault::BeforePublish,
            settled(Publication::NotPublished, 2),
            1,
        ),
        (
            PublicationFault::AfterPublish,
            settled(Publication::Uncertain, 3),
            2,
        ),
    ] {
        store.inject_next(fault).unwrap();
        let snapshot = session.read(KEY).unwrap();
        assert_eq!(
            increment_from(&mut session, &program, snapshot, 8),
            Ok((outcome, 1))
        );
        assert_eq!(session.read(KEY).unwrap(), Some(vec![value]));
    }
}

#[test]
fn malformed_schema_and_denied_grants_do_not_dispatch() {
    let store = SharedStore::new(1, 1).unwrap();
    let program = resolve(SOURCE);
    for (key, read, write) in [
        (KEY, true, false),
        (KEY, false, true),
        (b"other", true, true),
    ] {
        let mut session = store.grant(key, read, write, 1).unwrap();
        assert_eq!(
            increment_from(&mut session, &program, None, 1),
            Err(Refusal::Denied)
        );
    }
    let mut session = store.grant(KEY, true, true, 1).unwrap();
    for id in [
        "shared.uncertain",
        "shared.replace.present",
        "shared.replace.expected",
    ] {
        let changed = resolve(&SOURCE.replace(id, "shared.changed"));
        assert_eq!(
            increment_from(&mut session, &changed, None, 1),
            Err(Refusal::Channel)
        );
    }
    let invalid = resolve(&SOURCE.replace(
        "expected: expected(present, observed)",
        "expected: replacement(observed)",
    ));
    assert_eq!(
        increment_from(&mut session, &invalid, None, 1),
        Err(Refusal::Invalid)
    );
    for malformed in [vec![], vec![255], vec![1, 2]] {
        assert_eq!(
            increment_from(&mut session, &program, Some(malformed), 1),
            Err(Refusal::Counter)
        );
    }
    assert_eq!(session.read(KEY), Ok(None));
    assert_eq!(
        increment_from(&mut session, &program, None, 1),
        Err(Refusal::Limit)
    );
}

#[test]
fn a_failing_suffix_preserves_publication_even_if_uncertain() {
    for (fault, case, publication) in [
        (None, "Applied {} => 0", Publication::Applied),
        (
            Some(PublicationFault::AfterPublish),
            "Uncertain {} => 3",
            Publication::Uncertain,
        ),
    ] {
        let store = SharedStore::new(1, 1).unwrap();
        if let Some(fault) = fault {
            store.inject_next(fault).unwrap();
        }
        let source = SOURCE.replace(
            case,
            &format!("{} => 1 / observed", case.split_once(" =>").unwrap().0),
        );
        let program = resolve(&source);
        let mut session = worker(&store);
        let (result, attempts) = increment_from(&mut session, &program, None, 4).unwrap();
        assert_eq!(attempts, 1);
        assert_eq!(result.publication, publication);
        assert_eq!(result.source_result, Err(Refusal::Channel));
        assert_eq!(session.read(KEY), Ok(Some(vec![1])));
    }
}

#[test]
fn narrowing_fails_before_any_update_and_its_operand_cannot_hide_a_yield() {
    use semaprax::interpreter::{
        resumable::channel::{
            run_sequential_channel_resumable_effect as run, SequentialChannelResumableStep as Step,
        },
        ArgumentValue,
    };
    let overflow =
        resolve(&SOURCE.replace("u8_from_i64(observed + 1)", "u8_from_i64(observed + 2)"));
    let args = [ArgumentValue::Bool(true), ArgumentValue::Int(254)];
    let step = run(&overflow, "counter.increment", &args, 10_000)
        .unwrap()
        .step;
    let Step::LanguageFailure(status) = step else {
        panic!("expected checked range failure, got {step:?}")
    };
    assert_eq!(status.domain_id(), "semaprax.convert.v1");
    assert_eq!(status.code(), 1);
    let store = SharedStore::new(1, 1).unwrap();
    let mut session = store.grant(KEY, true, true, 1).unwrap();
    assert_eq!(
        session.run_checked(&overflow, "counter.increment", &args, 10_000),
        Err(Refusal::Channel)
    );
    assert_eq!(session.read(KEY), Ok(None));

    let source = r#"module shared.nested;
@id("inner")
fn inner(seed: i64) -> i64 yields i64 -> i64 {
    let answer = yield seed;
    answer
}
@id("outer")
fn outer(seed: i64) -> i64 yields i64 -> i64 {
    let answer = yield i64_from_u8(u8_from_i64(inner(seed)));
    answer
}
@id("main")
fn main() -> i64 { 0 }
"#;
    let nested = hir::resolve(&semaprax::parse(source, "nested.spx").unwrap()).unwrap();
    let errors = run(&nested, "outer", &[ArgumentValue::Int(0)], 10_000).unwrap_err();
    assert_eq!(errors[0].code, "SPX-H006");
    assert!(
        errors[0].message.contains("yielding callee `inner`"),
        "{errors:?}"
    );
}
