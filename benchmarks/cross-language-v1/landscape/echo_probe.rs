//! One checked invocation per process. The host writes one metadata line,
//! followed by exactly the stdout bytes released by the publication policy.
use semaprax::hosted_interpreter::{
    execute_language_command_with_publication_policy, HostedCommandBudget, HostedCommandInput,
    HostedPublicationFailure, HostedPublicationPolicy,
};
use semaprax::interpreter::CommandEvaluationOutcome;
use semaprax::{hir, parse, verify};
use std::io::{self, Read, Write};

const ECHO: &str = include_str!("../../../tests/fixtures/command-policy/echo.spx");
const STEPS: usize = 50_000;

fn main() {
    let mut args = std::env::args_os().skip(1);
    // Refuse to attribute a stale embedded fixture to a different source.
    assert_eq!(std::fs::read(args.next().unwrap()).unwrap(), ECHO.as_bytes());
    let limit: usize = args.next().unwrap().to_str().unwrap().parse().unwrap();
    assert!(args.next().is_none());
    let mut stdin = Vec::new();
    io::stdin().take(16_385).read_to_end(&mut stdin).unwrap();
    assert!(matches!(stdin.len(), 32 | 16_384) && stdin.contains(&0));
    let bytes = 2 * stdin.len();
    assert!(limit == bytes || limit == bytes - 1);

    let parsed = parse(ECHO, "echo.spx").unwrap();
    let diagnostics = verify::verify(&parsed);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let program = hir::resolve(&parsed).unwrap();
    hir::validate(&program).unwrap();
    let input = HostedCommandInput {
        arguments: Vec::new(),
        stdin,
    };
    let row = execute_language_command_with_publication_policy(
        &program,
        "line.run",
        &input,
        STEPS,
        HostedCommandBudget::default(),
        &HostedPublicationPolicy {
            allow_stdout: true,
            allow_stderr: true,
            max_stdout_bytes: Some(limit),
            max_stderr_bytes: None,
            max_total_bytes: None,
        },
    )
    .unwrap();
    let result = &row.result;
    let command = &result.command;
    assert_eq!(result.entry_id, "line.run");
    assert_eq!(result.budget.used, [0, 1, 2, 0]);
    assert_eq!(result.budget.failure, None);
    assert_eq!(command.evaluation.max_steps, STEPS);
    let steps = command.evaluation.steps_used;
    assert!(steps > 0 && steps < STEPS);
    assert!(command.stderr.is_empty());
    let status = if limit == bytes {
        assert!(result.completed);
        assert_eq!(row.publication_failure, None);
        assert_eq!(
            command.evaluation.outcome,
            CommandEvaluationOutcome::ReturnedBool(true)
        );
        assert_eq!(command.stdout.len(), bytes);
        "ReturnedBool(true)"
    } else {
        assert!(!result.completed);
        assert_eq!(
            row.publication_failure,
            Some(HostedPublicationFailure::StdoutLimit)
        );
        assert_eq!(
            command.evaluation.outcome,
            CommandEvaluationOutcome::GuardError("hosted command publication denied".into())
        );
        // Inspect the original vectors. Copying an empty one loses its capacity.
        assert_eq!(command.stdout.capacity(), 0);
        assert_eq!(command.stderr.capacity(), 0);
        "StdoutLimit"
    };
    let mut out = io::stdout().lock();
    let [args, reads, writes, errors] = result.budget.used;
    writeln!(out, "{status} {steps} {args} {reads} {writes} {errors}").unwrap();
    out.write_all(&command.stdout).unwrap();
}
