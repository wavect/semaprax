//! A checked deadline can return only after a successful settlement.
use super::{Fixture, TIMEOUT_SOURCE};
use semaprax::interpreter::CommandEvaluationOutcome;
use semaprax::process_provider::{
    ProcessFailure as Failure, ProcessOutput, ProcessProvider, ProcessRequest, ProcessTermination,
};
use std::process::Command;

#[test]
fn checked_timeout_round_trips_with_explicit_graph_policy() {
    let source = semaprax::check(TIMEOUT_SOURCE, "app.spx").unwrap();
    let canonical = semaprax::format::canonical(&source);
    let parsed = semaprax::check(&canonical, "app.spx").unwrap();
    assert_eq!(semaprax::format::canonical(&parsed), canonical);
    let graph: serde_json::Value =
        serde_json::from_str(&semaprax::graph::to_json(&parsed).unwrap()).unwrap();
    let calls = graph["bounded_process_io"]["calls"].as_array().unwrap();
    assert_eq!(calls.len(), 2);
    for call in calls {
        assert_eq!(call["operation"], "core.host.process-run-checked");
        assert_eq!(call["effect"], "process.execute");
        assert_eq!(
            call["timeout"],
            "empty-owned-bytes-only-after-confirmed-settlement"
        );
    }
    let old = semaprax::check(
        &TIMEOUT_SOURCE.replace("process_run_checked", "process_run"),
        "app.spx",
    )
    .unwrap();
    let graph: serde_json::Value =
        serde_json::from_str(&semaprax::graph::to_json(&old).unwrap()).unwrap();
    for call in graph["bounded_process_io"]["calls"].as_array().unwrap() {
        assert_eq!(call["operation"], "core.host.process-run");
        assert!(call.get("timeout").is_none());
    }
}

struct Script {
    first: Result<ProcessOutput, Failure>,
    second: Result<ProcessOutput, Failure>,
    fail_settle: usize,
    settlements: usize,
    tools: Vec<u64>,
}

impl ProcessProvider for Script {
    fn run(&mut self, req: &ProcessRequest) -> Result<ProcessOutput, Failure> {
        assert_eq!(
            req,
            &ProcessRequest::from_wire(7 + self.tools.len() as u64, &[0; 4], 4, &[], 0, 100, 2, 2)
                .unwrap()
        );
        assert_eq!(
            self.settlements,
            self.tools.len(),
            "a second launch preceded settlement"
        );
        self.tools.push(req.tool());
        match self.tools.len() {
            1 => self.first.clone(),
            2 => self.second.clone(),
            _ => panic!("unexpected retry"),
        }
    }

    fn settle(&mut self) -> Result<(), Failure> {
        self.settlements += 1;
        if self.settlements == self.fail_settle {
            Err(Failure::SettlementFailed)
        } else {
            Ok(())
        }
    }
}

#[test]
fn checked_timeout_is_recoverable_only_after_confirmation() {
    let fixture = Fixture::new();
    fixture.emit_source(TIMEOUT_SOURCE);
    let complete = |termination| {
        Ok(ProcessOutput {
            termination,
            stdout: vec![65],
            stderr: vec![33],
        })
    };
    let second = || complete(ProcessTermination::Exited(7));
    let timeout = || Err(Failure::TimedOut);
    semaprax::project::with_authenticated_project(&fixture.0.join("semaprax.toml"), |snapshot| {
        for (first, next, fail_settle, launches, settlements, expected) in [
            (timeout(), second(), 0, 2, 2, Ok(true)),
            (timeout(), timeout(), 0, 2, 3, Ok(false)),
            (timeout(), second(), 1, 1, 2, Err(4)),
            (timeout(), second(), 2, 2, 2, Err(7)),
            (timeout(), timeout(), 2, 2, 3, Err(4)),
            (timeout(), Err(Failure::LaunchFailed), 0, 2, 2, Err(3)),
            (
                complete(ProcessTermination::Exited(0)),
                second(),
                0,
                1,
                1,
                Ok(false),
            ),
            (
                complete(ProcessTermination::Exited(u32::MAX)),
                second(),
                0,
                1,
                1,
                Ok(false),
            ),
            (
                complete(ProcessTermination::Signalled(9)),
                second(),
                0,
                1,
                1,
                Ok(false),
            ),
            (
                complete(ProcessTermination::Signalled(0)),
                second(),
                0,
                1,
                1,
                Err(6),
            ),
            (Err(Failure::AuthorityDenied), second(), 0, 1, 1, Err(2)),
            (Err(Failure::CapacityExceeded), second(), 0, 1, 1, Err(5)),
            (Err(Failure::Cancelled), second(), 0, 1, 1, Err(8)),
            (Err(Failure::SettlementFailed), second(), 0, 1, 1, Err(7)),
        ] {
            let mut provider = Script {
                first,
                second: next,
                fail_settle,
                settlements: 0,
                tools: vec![],
            };
            let result =
                snapshot.execute_process_command(&Default::default(), &mut provider, 1_000_000)?;
            assert_eq!(provider.tools.len(), launches);
            assert_eq!(provider.settlements, settlements);
            match (expected, &result.evaluation.outcome) {
                (Ok(value), CommandEvaluationOutcome::ReturnedBool(actual)) => {
                    assert_eq!(*actual, value);
                    assert_eq!(result.stdout, [0; 4]);
                    assert_eq!(result.stderr, [0; 4]);
                }
                (Err(code), CommandEvaluationOutcome::LanguageFailure(status)) => {
                    assert_eq!(status.domain_id(), "semaprax.process.v1");
                    assert_eq!(status.code(), code);
                    assert!(result.stdout.is_empty() && result.stderr.is_empty());
                }
                _ => panic!("expected {expected:?}, got {result:?}"),
            }
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn native_checked_timeout_callbacks() {
    if !crate::backend_tools::command_available("clang") {
        return;
    }
    let fixture = Fixture::new();
    let unit = format!(
        "{}\n{}\n{}",
        include_str!("process_alloc_fixture.c"),
        fixture.emit_source(TIMEOUT_SOURCE).0,
        include_str!("process_timeout.c")
    );
    for optimization in ["-O0", "-O2"] {
        let binary =
            crate::backend::Binary::with_flags("process_timeout", &unit, None, &[optimization]);
        let output = binary.command().output().unwrap();
        assert!(
            output.status.success(),
            "{:?}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
        for mode in ["unknown-status", "unknown-settlement"] {
            assert!(
                !binary
                    .command()
                    .arg(mode)
                    .output()
                    .unwrap()
                    .status
                    .success(),
                "accepted {mode}"
            );
        }
    }
}

#[test]
fn wasm_checked_timeout_callbacks() {
    if cfg!(windows) || !crate::backend_tools::command_available("node") {
        return;
    }
    let fixture = Fixture::new();
    let module = fixture.0.join("timeout.wasm");
    let script = fixture.0.join("timeout.mjs");
    std::fs::write(&module, fixture.emit_source(TIMEOUT_SOURCE).1).unwrap();
    std::fs::write(
        &script,
        format!(
            "{}\n{}",
            include_str!("environment_provider_fixture.mjs"),
            include_str!("process_timeout.mjs")
        ),
    )
    .unwrap();
    let output = Command::new("node")
        .arg(script)
        .arg(module)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
