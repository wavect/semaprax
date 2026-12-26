//! Failed items can stay in a batch long after their evaluator is gone.
//! Measure the backing still owned by the returned transcripts, not RSS.
use semaprax::hosted_interpreter::{
    execute_language_command_batch, BudgetFailureKind, CommandEffect, HostedBatchItem,
    HostedBatchLimits, HostedCommandBudget, HostedCommandInput, HostedPublicationPolicy,
};
use semaprax::interpreter::CommandEvaluationOutcome;
use semaprax::{hir, parse, verify};

const ECHO: &str = include_str!("../fixtures/command-policy/echo.spx");
const ALLOW: HostedPublicationPolicy = HostedPublicationPolicy {
    allow_stdout: true,
    allow_stderr: true,
    max_stdout_bytes: None,
    max_stderr_bytes: None,
    max_total_bytes: None,
};

fn resolved(source: &str) -> hir::ResolvedProgram {
    let program = parse(source, "echo.spx").unwrap();
    let diagnostics = verify::verify(&program);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    hir::resolve(&program).unwrap()
}

fn input(n: usize) -> HostedCommandInput {
    HostedCommandInput {
        arguments: Vec::new(),
        stdin: vec![0x5a; n],
    }
}

// Also usable as a standalone comparison against an older library. Inspect
// the original Vecs by reference because cloning empty Vecs loses capacity.
pub(super) fn failed_batch_capacity() -> usize {
    let mut budget = HostedCommandBudget::default();
    budget.invocation.stdout_write.minimum = 3;
    let batch = execute_language_command_batch(
        &resolved(ECHO),
        "line.run",
        &vec![input(16_384); 64],
        HostedBatchLimits {
            max_steps_per_item: 50_000,
            max_total_steps: 64 * 50_000,
            max_total_output_bytes: 0,
        },
        &budget,
        &ALLOW,
    )
    .unwrap();
    assert_eq!(batch.items.len(), 64);
    assert_eq!(batch.output_bytes, 0);
    assert_eq!(batch.stopped, None);
    let mut retained = 0;
    let mut steps = 0;
    for item in &batch.items {
        let HostedBatchItem::Executed(row) = item else {
            panic!("each item must execute");
        };
        let result = &row.result;
        assert!(!result.completed);
        assert_eq!(row.publication_failure, None);
        assert_eq!(result.budget.used, [0, 1, 2, 0]);
        let failure = result.budget.failure.as_ref().unwrap();
        assert_eq!(failure.effect, CommandEffect::StdoutWrite);
        assert_eq!(failure.kind, BudgetFailureKind::Minimum);
        assert_eq!((failure.used, failure.limit), (2, 3));
        assert!(matches!(
            result.command.evaluation.outcome,
            CommandEvaluationOutcome::GuardError(_)
        ));
        assert!(result.command.stdout.is_empty() && result.command.stderr.is_empty());
        retained += result.command.stdout.capacity() + result.command.stderr.capacity();
        steps += result.command.evaluation.steps_used;
    }
    assert!(steps > 0);
    assert_eq!(batch.steps_used, steps);
    retained
}

#[test]
fn minimum_failure_drops_an_entire_batch_of_staged_output() {
    assert_eq!(failed_batch_capacity(), 0);
}

#[test]
fn maximum_denial_drops_both_channels_and_the_next_item_succeeds() {
    let source = ECHO
        .replace("uses {", "uses { process.stderr.write,")
        .replace(
            "let second = stdout_append(view);",
            "let err = stderr_append(view);
    let second = if first > 0usize { stdout_append(view) } else { err };",
        );
    let mut budget = HostedCommandBudget::default();
    budget.invocation.stdout_write.maximum = Some(1);
    let batch = execute_language_command_batch(
        &resolved(&source),
        "line.run",
        &[input(16_384), input(0)],
        HostedBatchLimits {
            max_steps_per_item: 50_000,
            max_total_steps: 100_000,
            max_total_output_bytes: 0,
        },
        &budget,
        &ALLOW,
    )
    .unwrap();
    let [HostedBatchItem::Executed(first), HostedBatchItem::Executed(next)] = &batch.items[..]
    else {
        panic!("both items must execute");
    };
    assert_eq!(batch.output_bytes, 0);
    assert_eq!(batch.stopped, None);
    assert_eq!(first.result.budget.used, [0, 1, 1, 1]);
    let failure = first.result.budget.failure.as_ref().unwrap();
    assert_eq!(failure.effect, CommandEffect::StdoutWrite);
    assert_eq!(failure.kind, BudgetFailureKind::Maximum);
    assert_eq!((failure.used, failure.limit), (1, 1));
    assert!(!first.result.completed);
    assert_eq!(first.publication_failure, None);
    assert_eq!(first.result.command.stdout.capacity(), 0);
    assert_eq!(first.result.command.stderr.capacity(), 0);
    assert_eq!(next.result.budget.used, [0, 1, 1, 1]);
    assert!(next.result.completed && next.result.budget.failure.is_none());
    assert_eq!(
        next.result.command.evaluation.outcome,
        CommandEvaluationOutcome::ReturnedBool(true)
    );
}

#[test]
fn exact_publication_limit_and_one_byte_short_keep_the_same_charges() {
    use semaprax::hosted_interpreter::{
        execute_language_command_with_publication_policy, HostedPublicationFailure,
    };
    let program = resolved(ECHO);
    let run = |limit| {
        execute_language_command_with_publication_policy(
            &program,
            "line.run",
            &input(16_384),
            50_000,
            HostedCommandBudget::default(),
            &HostedPublicationPolicy {
                max_total_bytes: Some(limit),
                ..ALLOW
            },
        )
        .unwrap()
    };
    let exact = run(32_768);
    assert!(exact.result.completed);
    assert_eq!(exact.result.command.stdout, vec![0x5a; 32_768]);
    assert_eq!(exact.result.budget.used, [0, 1, 2, 0]);
    let short = run(32_767);
    assert!(!short.result.completed);
    assert_eq!(
        short.publication_failure,
        Some(HostedPublicationFailure::TotalLimit)
    );
    assert_eq!(short.result.budget, exact.result.budget);
    assert_eq!(
        short.result.command.evaluation.steps_used,
        exact.result.command.evaluation.steps_used
    );
    assert_eq!(short.result.command.stdout.capacity(), 0);
    assert_eq!(short.result.command.stderr.capacity(), 0);
}

#[test]
fn access_denial_after_a_status_value_releases_both_buffers() {
    use semaprax::filesystem_provider::{FileReadAllowlist, FileReadDenial};
    use semaprax::hosted_interpreter::{execute_language_command_with_access, HostedCommandAccess};

    // A denied file_status returns a value. Both subsequent writes run
    // normally, and the access guard overrides that return at settlement.
    let source = ECHO
        .replace("permit {", "permit { fs.read,")
        .replace(
            "uses {",
            "uses { fs.read, process.args.read, process.stderr.write,",
        )
        .replace(
            "let owned =",
            "let name = arg_utf8(0usize);
    let code = file_status(name);
    let owned =",
        )
        .replace("let second = stdout_append", "let second = stderr_append")
        .replace("first ==", "code != 0 && first ==");
    let mut files = FileReadAllowlist::replay(&[], 1, 64).unwrap();
    let mut request = input(16_384);
    request.arguments.push("outside.txt".into());
    let row = execute_language_command_with_access(
        &resolved(&source),
        "line.run",
        &request,
        50_000,
        HostedCommandBudget::default(),
        &ALLOW,
        HostedCommandAccess {
            files: Some(&mut files),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(files.denial(), Some(FileReadDenial::Scope));
    assert!(!row.result.completed);
    assert_eq!(row.publication_failure, None);
    assert_eq!(row.result.budget.used, [1, 1, 1, 1]);
    assert_eq!(row.result.budget.failure, None);
    assert_eq!(
        row.result.command.evaluation.outcome,
        CommandEvaluationOutcome::GuardError("hosted command access denied".into())
    );
    assert_eq!(row.result.command.stdout.capacity(), 0);
    assert_eq!(row.result.command.stderr.capacity(), 0);
}
