//! Source checks, backend behavior and the Rust-hosted byte stream (#4150).
use semaprax::structured_tasks::pipeline::*;
use semaprax::{format, graph, hir, parse};
use serde_json::Value;

const SOURCE: &str = include_str!("../../../examples/task-pipeline.spx");
const LIMITS: Config = Config {
    workers: 2,
    capacity: 1,
    byte_limit: 4,
    max_steps: 100_000,
};

fn resolved(source: &str) -> hir::ResolvedProgram {
    hir::resolve(&parse(source, "pipeline.spx").unwrap()).unwrap()
}

fn inputs(n: u8) -> Vec<Vec<u8>> {
    (0..n).map(|id| vec![0, id, 1]).collect()
}

fn drained(report: &Report) {
    for hub in [&report.inbound, &report.outbound] {
        assert_eq!(hub.received + hub.discarded, hub.sent);
        assert!(hub.peak_messages <= LIMITS.capacity && hub.peak_bytes <= LIMITS.byte_limit);
    }
}

#[test]
fn chain_is_checked_printed_and_executed_in_source_order() {
    let program = parse(SOURCE, "pipeline.spx").unwrap();
    let canonical = format::canonical(&program);
    assert_eq!(
        canonical,
        format::canonical(&parse(&canonical, "pipeline.spx").unwrap())
    );
    let g: Value = serde_json::from_str(&graph::to_json(&program).unwrap()).unwrap();
    let f = g["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == "pipeline.process")
        .unwrap();
    let scope = &f["task_scopes"][0];
    let tasks = &scope["tasks"];
    for i in 0..3 {
        assert_eq!(tasks[i]["transfer"]["mode"], "own");
        if i > 0 {
            assert_eq!(tasks[i]["transfer"]["source"], tasks[i - 1]["id"]);
        }
    }
    assert_eq!(scope["join"], tasks[2]["id"]);
    let options = graph::AgentContextV2Options::new(
        0,
        16384,
        1,
        [graph::AgentContextFilter::Effects],
        graph::AgentContextDirection::Forward,
    )
    .unwrap();
    let context = graph::agent_context_v2_json(&program, "pipeline.process", &options)
        .unwrap()
        .unwrap();
    let context: Value = serde_json::from_str(&context).unwrap();
    assert_eq!(context["facts"][0]["task_scopes"][0], *scope);
    super::default_prints(&canonical, 42, "");
}

#[test]
fn invalid_topology_and_wrappers_are_refused() {
    for changed in [
        SOURCE.replace("consume(b)", "consume(a)"),
        SOURCE.replace("transform(a)", "transform(input)"),
        SOURCE.replace("join c", "join a"),
    ] {
        let errors = hir::resolve(&parse(&changed, "broken.spx").unwrap()).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|e| e.code == "SPX-T398" || e.code == "SPX-O101"),
            "{errors:?}"
        );
    }
    let decorated = SOURCE.replace(
        "fn process(input: own Bytes) -> i64",
        "fn process(input: own Bytes) -> i64 ensures result >= 0",
    );
    let program = resolved(&decorated);
    assert_eq!(
        Pipeline::prepare(&program, "pipeline.process")
            .err()
            .unwrap()[0]
            .code,
        "SPX-H009"
    );
}

#[test]
fn bounded_lanes_preserve_every_message_with_a_slow_consumer() {
    let program = resolved(SOURCE);
    let stream = Pipeline::prepare(&program, "pipeline.process").unwrap();
    for workers in [1, 2] {
        let mut observed = vec![];
        let report = stream
            .run(
                Config { workers, ..LIMITS },
                inputs(32),
                &Cancellation::new(),
                |index, value| {
                    assert_eq!(index, observed.len());
                    observed.push(value);
                    std::thread::sleep(std::time::Duration::from_millis(1));
                    true
                },
            )
            .unwrap();
        assert_eq!(report.end, End::Complete);
        assert_eq!(observed, (2..34).collect::<Vec<i64>>());
        assert_eq!(report.values, observed);
        assert_eq!(
            (report.inbound.received, report.outbound.received),
            (32, 32)
        );
        drained(&report);
    }
}

#[test]
fn cancellation_shutdown_and_registration_refusal() {
    let program = resolved(SOURCE);
    let stream = Pipeline::prepare(&program, "pipeline.process").unwrap();
    let cancel = Cancellation::new();
    let untouched = |_, _| panic!("called consumer");
    assert_eq!(
        stream.run(
            Config {
                capacity: 0,
                ..LIMITS
            },
            inputs(1),
            &cancel,
            untouched
        ),
        Err(Error::Configuration)
    );
    assert_eq!(
        stream.run(LIMITS, vec![vec![0; 5]], &cancel, untouched),
        Err(Error::InputTooLarge)
    );
    assert_eq!(
        stream.run(LIMITS, vec![], &cancel, untouched).unwrap().end,
        End::Complete
    );
    cancel.cancel();
    let report = stream.run(LIMITS, inputs(2), &cancel, untouched).unwrap();
    assert_eq!(report.end, End::Cancelled);
    assert_eq!(report.inbound.sent, 0);
    for mode in [End::Cancelled, End::ConsumerClosed, End::ConsumerPanicked] {
        let cancel = Cancellation::new();
        let report = stream
            .run(LIMITS, inputs(24), &cancel, |i, _| {
                if i < 2 {
                    return true;
                }
                match mode {
                    End::Cancelled => {
                        cancel.cancel();
                        true
                    }
                    End::ConsumerClosed => false,
                    _ => panic!("observer stopped"),
                }
            })
            .unwrap();
        assert_eq!(report.end, mode);
        assert_eq!(report.values, [2, 3, 4]);
        drained(&report);
    }
}

#[test]
fn a_checked_failure_has_no_later_output() {
    let source = SOURCE.replace("byte_len(view) + first", "1 / (first - 2)");
    let program = resolved(&source);
    let stream = Pipeline::prepare(&program, "pipeline.process").unwrap();
    let report = stream
        .run(LIMITS, inputs(10), &Cancellation::new(), |_, _| true)
        .unwrap();
    assert!(
        matches!(
            report.end,
            End::Failed {
                index: 2,
                stage: Stage::Consume,
                failure: Failure::Language(_)
            }
        ),
        "{report:?}"
    );
    assert_eq!(report.values, [0, -1]);
    drained(&report);
    super::default_fails(&source, super::ARITHMETIC, "semaprax.arithmetic.v1 4");
}

#[test]
fn failed_producer_and_transform_drain_without_publication() {
    for (stage, source) in [
        (
            Stage::Produce,
            SOURCE.replace(
                "fn produce(input: own Bytes) -> Bytes",
                "fn produce(input: own Bytes) -> Bytes requires false",
            ),
        ),
        (
            Stage::Transform,
            SOURCE.replace(
                "fn transform(input: own Bytes) -> Bytes",
                "fn transform(input: own Bytes) -> Bytes requires false",
            ),
        ),
    ] {
        let program = resolved(&source);
        let stream = Pipeline::prepare(&program, "pipeline.process").unwrap();
        let report = stream
            .run(LIMITS, inputs(24), &Cancellation::new(), |_, _| {
                panic!("unexpected output")
            })
            .unwrap();
        assert!(
            matches!(report.end, End::Failed { index: 0, stage: failed, failure: Failure::Language(_) } if stage == failed),
            "{report:?}"
        );
        assert!(report.values.is_empty());
        drained(&report);
    }
}
