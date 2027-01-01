//! Interpreter decisions and portable task search projections (#4154).
use semaprax::structured_tasks::search::*;

const SOURCE: &str = include_str!("../../../benchmarks/cpu-checkpoints-v1/callbacks.spx");
fn config(points: usize, child: Option<(usize, usize)>) -> Config {
    Config {
        workers: 4,
        max_steps: 1_000_000,
        budget: Budget {
            depth: 3,
            points,
            child,
        },
    }
}

#[test]
fn portable_search_checks_every_join_and_child_limit() {
    let search = Search::prepare(SOURCE).unwrap();
    let cancel = Cancellation::new();
    let baseline = search.run(config(30, None), &cancel).unwrap();
    let Outcome::Complete(value) = *baseline.outcome() else {
        panic!("{baseline:?}")
    };
    assert_eq!(value, 464);
    let text = search.replay(&baseline).unwrap();
    super::default_prints(&text, value, "");
    let parsed = semaprax::parse(&text, "search.spx").unwrap();
    let formatted = semaprax::format::canonical(&parsed);
    assert_eq!(
        semaprax::format::canonical(&semaprax::parse(&formatted, "search.spx").unwrap()),
        formatted
    );
    let g: serde_json::Value =
        serde_json::from_str(&semaprax::graph::to_json(&parsed).unwrap()).unwrap();
    assert!(g["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f["id"] == "search.projection.tree"
            && f["task_scopes"][0]["tasks"].as_array().unwrap().len() == 3));
    for (limit, point, reason) in [
        (config(0, None), 0, Reason::Parent),
        (config(29, None), 29, Reason::Parent),
        (config(30, Some((2, 3))), 4, Reason::Child(2)),
    ] {
        let receipt = search.run(limit, &cancel).unwrap();
        assert_eq!(receipt.outcome(), &Outcome::Cancelled { point, reason });
        let decision = receipt.decision();
        assert_eq!(decision["ordinal"], point);
        assert_eq!(decision["phase"], if point == 0 { "enter" } else { "join" });
        let projected = search.replay(&receipt).unwrap();
        super::default_prints(&projected, -1 - point as i64, "");
    }
}

#[test]
fn cancellation_and_drift_do_not_reuse_an_old_decision() {
    let search = Search::prepare(SOURCE).unwrap();
    let cancel = Cancellation::new();
    cancel.cancel();
    let receipt = search.run(config(30, None), &cancel).unwrap();
    assert_eq!(
        receipt.outcome(),
        &Outcome::Cancelled {
            point: 0,
            reason: Reason::External
        }
    );
    assert_eq!(receipt.decision()["reason"], "external");
    assert!(search.replay(&receipt).is_ok());
    let changed = Search::prepare(&format!("{SOURCE}\n")).unwrap();
    assert_eq!(changed.replay(&receipt), Err(Error::Drift));
    assert_eq!(
        search.run(config(30, Some((8, 3))), &Cancellation::new()),
        Err(Error::Configuration)
    );
}

#[test]
fn earliest_callback_failure_survives_a_later_cutoff() {
    let source = SOURCE.replace(
        "fn leaf(seed: i64) -> i64",
        "fn leaf(seed: i64) -> i64 requires seed != 8 && seed != 12",
    );
    let search = Search::prepare(&source).unwrap();
    for workers in [1, 4] {
        let config = Config {
            workers,
            ..config(29, None)
        };
        let receipt = search.run(config, &Cancellation::new()).unwrap();
        assert!(
            matches!(
                receipt.outcome(),
                Outcome::Failed {
                    point: 3,
                    failure: Failure::Language(_)
                }
            ),
            "{receipt:?}"
        );
        let projection = search.replay(&receipt).unwrap();
        if workers == 4 {
            super::default_fails(
                &projection,
                ["requires seed != 8"; 2],
                "semaprax.contract.v1 1",
            );
        }
    }
}
