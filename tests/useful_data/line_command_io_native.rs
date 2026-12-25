use std::path::Path;

use semaprax::hosted_interpreter::{execute_language_command, HostedCommandInput};
use semaprax::interpreter::CommandEvaluationOutcome;
use semaprax::{codegen, hir, parse, verify};

use crate::piped_command;

const SOURCE: &str = r#"
module test.line_command;

permit { process.args.read, process.stderr.write, process.stdin.read, process.stdout.write }

@id("line.run")
fn run() -> bool
    uses { process.stdin.read, process.stdout.write }
{
    let owned = stdin_read();
    let input = bytes_as_slice(owned);
    let view = byte_range(input, 0usize, byte_len(input));
    let first = stdout_append(view);
    let second = stdout_append(view);
    first == byte_len(view) && second == byte_len(view)
}

@id("main")
fn main() -> i64 { 0 }
"#;

fn resolved(source: &str) -> hir::ResolvedProgram {
    let ast = parse(source, Path::new("line-command.spx")).unwrap();
    let diagnostics = verify::verify(&ast);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    hir::resolve(&ast).unwrap()
}

#[test]
fn interpreter_range_and_cumulative_append_have_exact_failure_domains() {
    let program = resolved(SOURCE);
    let exact_input = vec![0x5a; 32_768];
    let exact = execute_language_command(
        &program,
        "line.run",
        &HostedCommandInput {
            arguments: Vec::new(),
            stdin: exact_input.clone(),
        },
        50_000,
    )
    .unwrap();
    assert_eq!(
        exact.evaluation.outcome,
        CommandEvaluationOutcome::ReturnedBool(true)
    );
    assert_eq!(exact.stdout.len(), 65_536);
    assert_eq!(&exact.stdout[..32_768], exact_input);
    assert_eq!(&exact.stdout[32_768..], exact_input);
    assert!(exact.stderr.is_empty());

    let overflow = execute_language_command(
        &program,
        "line.run",
        &HostedCommandInput {
            arguments: Vec::new(),
            stdin: vec![0x5a; 32_769],
        },
        50_000,
    )
    .unwrap();
    let CommandEvaluationOutcome::LanguageFailure(status) = overflow.evaluation.outcome else {
        panic!("expected cumulative output failure");
    };
    assert_eq!(status.domain_id(), "semaprax.command-output.v1");
    assert_eq!(status.code(), 1);
    assert!(overflow.stdout.is_empty());
    assert!(overflow.stderr.is_empty());

    let out_of_bounds = SOURCE.replacen(
        "byte_range(input, 0usize, byte_len(input))",
        "byte_range(input, 0usize, byte_len(input) + 1usize)",
        1,
    );
    let failed = execute_language_command(
        &resolved(&out_of_bounds),
        "line.run",
        &HostedCommandInput {
            arguments: Vec::new(),
            stdin: vec![1, 2, 3],
        },
        50_000,
    )
    .unwrap();
    let CommandEvaluationOutcome::LanguageFailure(status) = failed.evaluation.outcome else {
        panic!("expected byte-range failure");
    };
    assert_eq!(status.domain_id(), "semaprax.byte-range.v1");
    assert_eq!(status.code(), 2);
    assert!(failed.stdout.is_empty());
}

#[test]
fn native_o0_o2_accept_exact_output_capacity_and_discard_overflow() {
    if !crate::backend_tools::command_available("clang") {
        return;
    }
    let generated = codegen::emit_hir_c_with_line_command_io(&resolved(SOURCE), "line.run")
        .expect("line command must lower to native C11");
    assert!(generated.contains("spx_byte_range_v1"));
    assert!(generated.contains("spx_host_command_stdout_append_v1"));
    assert!(generated.contains("semaprax.command-output.v1"));

    for optimization in ["-O0", "-O2"] {
        let binary = crate::backend::Binary::program(
            "line_command_io_native",
            &generated,
            Some(optimization),
        );

        let (exact, written) = piped_command::run(&mut binary.command(), &vec![0x5a; 32_768]);
        written.unwrap();
        assert_eq!(exact.status.code(), Some(0));
        assert_eq!(exact.stdout, vec![0x5a; 65_536]);
        assert!(exact.stderr.is_empty());

        let (overflow, written) = piped_command::run(&mut binary.command(), &vec![0x5a; 32_769]);
        written.unwrap();
        assert_eq!(overflow.status.code(), Some(2));
        assert!(overflow.stdout.is_empty());
        // The sentence, and the status of the output that did not fit.
        assert_eq!(
            overflow.stderr,
            b"SEMAPRAX language command failed\n  language status semaprax.status.v1/semaprax.command-output.v1/1\n"
        );
    }
}

#[test]
fn hosted_budget_operation_counts_and_settles_without_publishing_on_denial() {
    use semaprax::hosted_interpreter::{
        execute_language_command_budgeted, BudgetFailureKind, CommandEffect, EffectLimit,
        HostedCommandBudget,
    };
    let program = resolved(SOURCE);
    let input = HostedCommandInput {
        arguments: Vec::new(),
        stdin: b"secret".to_vec(),
    };
    for (maximum, expected_used, succeeds) in [(0, 0, false), (1, 1, false), (2, 2, true)] {
        let mut budget = HostedCommandBudget {
            max_events: 1,
            ..Default::default()
        };
        budget.invocation.stdout_write = EffectLimit {
            minimum: 0,
            maximum: Some(maximum),
        };
        let result =
            execute_language_command_budgeted(&program, "line.run", &input, 50_000, budget)
                .unwrap();
        assert_eq!(result.budget.used[2], expected_used);
        if succeeds {
            assert_eq!(
                result.command.evaluation.outcome,
                CommandEvaluationOutcome::ReturnedBool(true)
            );
            assert_eq!(result.command.stdout, b"secretsecret");
            assert_eq!(result.budget.failure, None);
        } else {
            let failure = result.budget.failure.as_ref().unwrap();
            assert_eq!(failure.kind, BudgetFailureKind::Maximum);
            assert_eq!(failure.effect, CommandEffect::StdoutWrite);
            assert_eq!(failure.used, expected_used);
            assert_eq!(failure.limit, maximum);
            assert!(result.command.stdout.is_empty());
            assert!(result.command.stderr.is_empty());
        }
        assert!(result.budget.events.len() <= 1);
        assert!(!format!("{:?}", result.budget).contains("secret"));
    }
    let legacy = execute_language_command(&program, "line.run", &input, 50_000).unwrap();
    assert_eq!(legacy.stdout, b"secretsecret");
}

#[test]
fn hosted_batch_admission_fuel_and_output_boundaries() {
    use semaprax::hosted_interpreter::{
        execute_language_command_batch, execute_language_command_with_publication_policy,
        HostedBatchItem, HostedBatchLimits, HostedBatchStop, HostedCommandBudget,
        HostedPublicationPolicy,
    };
    let program = resolved(SOURCE);
    let input = HostedCommandInput {
        arguments: Vec::new(),
        stdin: b"abc".to_vec(),
    };
    let inputs = vec![input.clone(), input.clone(), input.clone()];
    let policy = HostedPublicationPolicy {
        allow_stdout: true,
        allow_stderr: true,
        max_stdout_bytes: None,
        max_stderr_bytes: None,
        max_total_bytes: None,
    };
    let budget = HostedCommandBudget::default();
    let single = execute_language_command_with_publication_policy(
        &program,
        "line.run",
        &input,
        50_000,
        budget.clone(),
        &policy,
    )
    .unwrap();
    let work = single.result.command.evaluation.steps_used;
    let limits = HostedBatchLimits {
        max_steps_per_item: 50_000,
        max_total_steps: work * 2,
        max_total_output_bytes: 12,
    };
    let run = |items: &[HostedCommandInput], limits| {
        execute_language_command_batch(&program, "line.run", items, limits, &budget, &policy)
            .unwrap()
    };
    let batch = run(&inputs, limits);
    assert_eq!(batch.steps_used, work * 2);
    assert_eq!(batch.output_bytes, 12);
    assert_eq!(batch.stopped, Some(HostedBatchStop::TotalSteps));
    for row in &batch.items[..2] {
        assert!(matches!(row, HostedBatchItem::Executed(value)
            if value.result.command.stdout == single.result.command.stdout
            && value.result.command.evaluation.outcome == single.result.command.evaluation.outcome
            && value.result.command.evaluation.steps_used == work
            && value.result.budget == single.result.budget));
    }
    assert_eq!(
        batch.items[2],
        HostedBatchItem::NotRun(HostedBatchStop::TotalSteps)
    );
    let short = run(
        &inputs,
        HostedBatchLimits {
            max_total_steps: work * 2 - 1,
            ..limits
        },
    );
    assert!(matches!(&short.items[1], HostedBatchItem::Executed(row)
        if matches!(row.result.command.evaluation.outcome, CommandEvaluationOutcome::FuelExhausted)));
    assert_eq!(
        short.items[2],
        HostedBatchItem::NotRun(HostedBatchStop::TotalSteps)
    );
    let output = run(
        &inputs,
        HostedBatchLimits {
            max_total_steps: work * 3,
            max_total_output_bytes: 11,
            ..limits
        },
    );
    assert!(matches!(&output.items[1], HostedBatchItem::OutputLimit(row)
        if row.result.command.stdout.is_empty() && row.result.command.stderr.is_empty()));
    assert_eq!(output.output_bytes, 6);
    assert_eq!(
        output.items[2],
        HostedBatchItem::NotRun(HostedBatchStop::TotalOutputBytes)
    );
    let zero = run(
        &inputs,
        HostedBatchLimits {
            max_total_steps: 0,
            ..limits
        },
    );
    assert_eq!(zero.steps_used, 0);
    assert!(zero
        .items
        .iter()
        .all(|row| *row == HostedBatchItem::NotRun(HostedBatchStop::TotalSteps)));
    let zero_output = run(
        &inputs,
        HostedBatchLimits {
            max_total_steps: work * 3,
            max_total_output_bytes: 0,
            ..limits
        },
    );
    assert!(
        matches!(&zero_output.items[0], HostedBatchItem::OutputLimit(row)
        if row.result.command.stdout.is_empty() && row.result.command.stderr.is_empty())
    );
    assert_eq!(
        zero_output.items[1],
        HostedBatchItem::NotRun(HostedBatchStop::TotalOutputBytes)
    );
    let empty = run(
        &[HostedCommandInput::default()],
        HostedBatchLimits {
            max_total_steps: 50_000,
            max_total_output_bytes: 0,
            ..limits
        },
    );
    assert!(matches!(&empty.items[0], HostedBatchItem::Executed(row) if row.result.completed));
    assert_eq!(empty.output_bytes, 0);
    let mut invalid = inputs.clone();
    invalid[2].arguments.push("bad\0arg".to_owned());
    assert!(execute_language_command_batch(
        &program, "line.run", &invalid, limits, &budget, &policy
    )
    .is_err());
    assert!(
        execute_language_command_batch(&program, "missing", &inputs, limits, &budget, &policy)
            .is_err()
    );
    assert!(
        execute_language_command_batch(&program, "line.run", &[], limits, &budget, &policy)
            .is_err()
    );
    let parameterized = resolved(&SOURCE.replace(
        "@id(\"main\")",
        "@id(\"line.arg\") fn arg(x: i64) -> bool { x > 0 }\n@id(\"main\")",
    ));
    assert!(execute_language_command_batch(
        &parameterized,
        "line.arg",
        &inputs,
        limits,
        &budget,
        &policy
    )
    .is_err());
}

#[test]
fn hosted_batch_each_item_has_fresh_state_after_publication_failure() {
    use semaprax::hosted_interpreter::{
        execute_language_command_batch, HostedBatchItem, HostedBatchLimits, HostedCommandBudget,
        HostedPublicationFailure, HostedPublicationPolicy,
    };
    let program = resolved(SOURCE);
    let inputs = vec![
        HostedCommandInput {
            arguments: Vec::new(),
            stdin: b"secret".to_vec(),
        },
        HostedCommandInput::default(),
    ];
    let policy = HostedPublicationPolicy {
        allow_stdout: false,
        allow_stderr: true,
        max_stdout_bytes: None,
        max_stderr_bytes: None,
        max_total_bytes: None,
    };
    let result = execute_language_command_batch(
        &program,
        "line.run",
        &inputs,
        HostedBatchLimits {
            max_steps_per_item: 50_000,
            max_total_steps: 100_000,
            max_total_output_bytes: 0,
        },
        &HostedCommandBudget::default(),
        &policy,
    )
    .unwrap();
    assert!(matches!(&result.items[0], HostedBatchItem::Executed(row)
        if row.publication_failure == Some(HostedPublicationFailure::StdoutDenied)
        && row.result.command.stdout.is_empty()));
    assert!(matches!(&result.items[1], HostedBatchItem::Executed(row)
        if row.result.completed && row.result.budget.used[2] == 2 && row.result.command.stdout.is_empty()));
}

#[test]
fn hosted_batch_passes_distinct_arguments_with_fresh_counters() {
    use semaprax::hosted_interpreter::{
        execute_language_command_batch, EffectLimit, HostedBatchItem, HostedBatchLimits,
        HostedCommandBudget, HostedPublicationPolicy,
    };
    let source = r#"
module test.batch_args;
permit { process.args.read, process.stderr.write, process.stdin.read, process.stdout.write }
@id("line.run") fn run() -> bool uses { process.args.read, process.stdout.write } {
    let value = arg_utf8(0usize);
    let bytes = str_as_bytes(value);
    stdout_append(bytes) == byte_len(bytes)
}
@id("main") fn main() -> i64 { 0 }
"#;
    let program = resolved(source);
    let inputs = ["first", "second"].map(|s| HostedCommandInput {
        arguments: vec![s.to_owned()],
        stdin: Vec::new(),
    });
    let mut budget = HostedCommandBudget::default();
    budget.invocation.arguments_read = EffectLimit {
        minimum: 1,
        maximum: Some(1),
    };
    let policy = HostedPublicationPolicy {
        allow_stdout: true,
        allow_stderr: true,
        max_stdout_bytes: None,
        max_stderr_bytes: None,
        max_total_bytes: None,
    };
    let result = execute_language_command_batch(
        &program,
        "line.run",
        &inputs,
        HostedBatchLimits {
            max_steps_per_item: 50_000,
            max_total_steps: 100_000,
            max_total_output_bytes: 11,
        },
        &budget,
        &policy,
    )
    .unwrap();
    for (row, expected) in result
        .items
        .iter()
        .zip([b"first".as_slice(), b"second".as_slice()])
    {
        assert!(
            matches!(row, HostedBatchItem::Executed(value) if value.result.completed
            && value.result.command.stdout == expected && value.result.budget.used[0] == 1)
        );
    }
}

#[test]
fn hosted_budget_minima_are_independent_and_only_apply_on_normal_return() {
    use semaprax::hosted_interpreter::{
        execute_language_command_budgeted, BudgetFailureKind, CommandEffect, EffectLimit,
        HostedCommandBudget,
    };
    let program = resolved(SOURCE);
    let input = HostedCommandInput {
        arguments: Vec::new(),
        stdin: b"x".to_vec(),
    };
    for (slot, expected) in [
        (0, CommandEffect::ArgumentsRead),
        (1, CommandEffect::StdinRead),
        (2, CommandEffect::StdoutWrite),
        (3, CommandEffect::StderrWrite),
    ] {
        let mut budget = HostedCommandBudget::default();
        let minimum = if slot == 1 {
            2
        } else if slot == 2 {
            3
        } else {
            1
        };
        let limit = EffectLimit {
            minimum,
            maximum: None,
        };
        match slot {
            0 => budget.invocation.arguments_read = limit,
            1 => budget.invocation.stdin_read = limit,
            2 => budget.invocation.stdout_write = limit,
            _ => budget.invocation.stderr_write = limit,
        }
        let result =
            execute_language_command_budgeted(&program, "line.run", &input, 50_000, budget)
                .unwrap();
        let failure = result.budget.failure.unwrap();
        assert_eq!(failure.kind, BudgetFailureKind::Minimum);
        assert_eq!(failure.effect, expected);
        assert!(result.command.stdout.is_empty());
    }
    let false_source = SOURCE.replace(
        "first == byte_len(view) && second == byte_len(view)",
        "false",
    );
    let mut enough = HostedCommandBudget::default();
    enough.invocation.stdout_write.minimum = 2;
    let returned_false = execute_language_command_budgeted(
        &resolved(&false_source),
        "line.run",
        &input,
        50_000,
        enough,
    )
    .unwrap();
    assert_eq!(
        returned_false.command.evaluation.outcome,
        CommandEvaluationOutcome::ReturnedBool(false)
    );
    assert_eq!(returned_false.command.stdout, b"xx");
    let mut refused = HostedCommandBudget::default();
    refused.invocation.stdin_read.maximum = Some(0);
    let denied =
        execute_language_command_budgeted(&program, "line.run", &input, 50_000, refused).unwrap();
    assert_eq!(
        denied.budget.failure.unwrap().effect,
        CommandEffect::StdinRead
    );
    assert_eq!(denied.budget.used[1], 0);
    assert!(denied.command.stdout.is_empty());
    let mut budget = HostedCommandBudget::default();
    budget.invocation.stderr_write.minimum = 1;
    let failed =
        execute_language_command_budgeted(&program, "line.run", &input, 1, budget).unwrap();
    assert_eq!(
        failed.command.evaluation.outcome,
        CommandEvaluationOutcome::FuelExhausted
    );
    assert_eq!(failed.budget.failure, None);
}

#[test]
fn hosted_budget_nested_frames_bubble_and_are_fresh_per_call() {
    use semaprax::hosted_interpreter::{
        execute_language_command_budgeted, BudgetFailureKind, EffectLimit, HostedCommandBudget,
    };
    let nested = SOURCE.replace(
        "@id(\"line.run\")",
        "@id(\"line.helper\")\nfn helper(view: borrow Slice<u8>) -> usize uses { process.stdout.write } { stdout_append(view) }\n\n@id(\"line.run\")",
    ).replace("stdout_append(view)", "helper(view)");
    // Restore the helper implementation after replacing the two caller sites.
    let nested = nested.replacen("{ helper(view) }", "{ stdout_append(view) }", 1);
    let program = resolved(&nested);
    let input = HostedCommandInput {
        arguments: Vec::new(),
        stdin: b"x".to_vec(),
    };
    let mut budget = HostedCommandBudget {
        max_events: 8,
        ..Default::default()
    };
    let helper = semaprax::hosted_interpreter::CommandEffectLimits {
        stdout_write: EffectLimit {
            minimum: 1,
            maximum: Some(1),
        },
        ..Default::default()
    };
    budget.functions.insert("line.helper".to_owned(), helper);
    budget.invocation.stdout_write.maximum = Some(2);
    let success =
        execute_language_command_budgeted(&program, "line.run", &input, 50_000, budget.clone())
            .unwrap();
    assert_eq!(
        success.command.evaluation.outcome,
        CommandEvaluationOutcome::ReturnedBool(true)
    );
    assert_eq!(success.budget.used[2], 2);
    assert_eq!(success.command.stdout, b"xx");
    let mut both_limited = budget.clone();
    both_limited.invocation.stdout_write.maximum = Some(0);
    both_limited
        .functions
        .get_mut("line.helper")
        .unwrap()
        .stdout_write = EffectLimit {
        minimum: 0,
        maximum: Some(0),
    };
    let nearest =
        execute_language_command_budgeted(&program, "line.run", &input, 50_000, both_limited)
            .unwrap();
    assert_eq!(
        nearest.budget.failure.unwrap().function.as_deref(),
        Some("line.helper")
    );
    assert_eq!(nearest.budget.used[2], 0);
    budget.invocation.stdout_write.maximum = Some(1);
    let denied =
        execute_language_command_budgeted(&program, "line.run", &input, 50_000, budget.clone())
            .unwrap();
    let failure = denied.budget.failure.unwrap();
    assert_eq!(failure.kind, BudgetFailureKind::Maximum);
    assert_eq!(failure.function, None);
    assert!(denied.command.stdout.is_empty());
    budget.invocation.stdout_write.maximum = Some(2);
    budget
        .functions
        .get_mut("line.helper")
        .unwrap()
        .stdout_write
        .minimum = 2;
    budget
        .functions
        .get_mut("line.helper")
        .unwrap()
        .stdout_write
        .maximum = Some(2);
    let denied =
        execute_language_command_budgeted(&program, "line.run", &input, 50_000, budget).unwrap();
    let failure = denied.budget.failure.unwrap();
    assert_eq!(failure.kind, BudgetFailureKind::Minimum);
    assert_eq!(failure.function.as_deref(), Some("line.helper"));
    assert!(denied.command.stdout.is_empty());
}

#[test]
fn hosted_budget_counts_arguments_and_stderr_with_redacted_bounded_events() {
    use semaprax::hosted_interpreter::{
        execute_language_command_budgeted, CommandEffect, EffectLimit, HostedCommandBudget,
    };
    let source = r#"
module test.command_budget_inputs;
permit { process.args.read, process.stderr.write, process.stdin.read, process.stdout.write }
@id("line.run")
fn run() -> bool uses { process.args.read, process.stderr.write, process.stdout.write } {
    let count = args_len();
    let value = arg_utf8(0usize);
    let bytes = str_as_bytes(value);
    let out = stdout_append(bytes);
    let err = stderr_append(bytes);
    count == 1usize && out == byte_len(bytes) && err == byte_len(bytes)
}
@id("main") fn main() -> i64 { 0 }
"#;
    let program = resolved(source);
    let input = HostedCommandInput {
        arguments: vec!["private-argument".to_owned()],
        stdin: Vec::new(),
    };
    let mut budget = HostedCommandBudget {
        max_events: 1,
        ..Default::default()
    };
    budget.invocation.arguments_read = EffectLimit {
        minimum: 2,
        maximum: Some(2),
    };
    budget.invocation.stdout_write = EffectLimit {
        minimum: 1,
        maximum: Some(1),
    };
    budget.invocation.stderr_write = EffectLimit {
        minimum: 1,
        maximum: Some(1),
    };
    let success =
        execute_language_command_budgeted(&program, "line.run", &input, 50_000, budget.clone())
            .unwrap();
    assert!(success.completed);
    assert_eq!(success.entry_id, "line.run");
    assert_eq!(success.budget.used, [2, 0, 1, 1]);
    assert_eq!(success.budget.events.len(), 1);
    assert!(success.budget.events_truncated);
    assert_eq!(success.budget.dropped_events, 3);
    assert!(!format!("{:?}", success.budget).contains("private-argument"));
    budget.invocation.arguments_read = EffectLimit {
        minimum: 0,
        maximum: Some(1),
    };
    let denied =
        execute_language_command_budgeted(&program, "line.run", &input, 50_000, budget.clone())
            .unwrap();
    assert_eq!(
        denied.budget.failure.unwrap().effect,
        CommandEffect::ArgumentsRead
    );
    assert!(!denied.completed);
    assert!(denied.command.stdout.is_empty());
    assert!(denied.command.stderr.is_empty());
    budget.invocation.arguments_read = EffectLimit {
        minimum: 0,
        maximum: Some(2),
    };
    budget.invocation.stderr_write = EffectLimit {
        minimum: 0,
        maximum: Some(0),
    };
    let denied =
        execute_language_command_budgeted(&program, "line.run", &input, 50_000, budget).unwrap();
    assert_eq!(
        denied.budget.failure.unwrap().effect,
        CommandEffect::StderrWrite
    );
    assert!(denied.command.stdout.is_empty());
    assert!(denied.command.stderr.is_empty());
}

#[test]
fn hosted_publication_policy_settles_both_channels_and_preserves_failures() {
    use semaprax::hosted_interpreter::{
        execute_language_command_with_publication_policy, EffectLimit, HostedCommandBudget,
        HostedPublicationFailure as Failure, HostedPublicationPolicy,
    };
    let source = r#"
module test.publication;
permit { process.args.read, process.stderr.write, process.stdin.read, process.stdout.write }
@id("line.run")
fn run() -> bool uses { process.args.read, process.stderr.write, process.stdout.write } {
    let value = arg_utf8(0usize);
    let bytes = str_as_bytes(value);
    let out = stdout_append(bytes);
    let err = stderr_append(bytes);
    out == byte_len(bytes) && err == byte_len(bytes) && false
}
@id("main") fn main() -> i64 { 0 }
"#;
    let program = resolved(source);
    let input = HostedCommandInput {
        arguments: vec!["abc".to_owned()],
        stdin: Vec::new(),
    };
    let base = HostedPublicationPolicy {
        allow_stdout: true,
        allow_stderr: true,
        max_stdout_bytes: Some(3),
        max_stderr_bytes: Some(3),
        max_total_bytes: Some(6),
    };
    let run = |policy: &HostedPublicationPolicy, budget: HostedCommandBudget| {
        execute_language_command_with_publication_policy(
            &program, "line.run", &input, 50_000, budget, policy,
        )
        .unwrap()
    };
    let allowed = run(&base, HostedCommandBudget::default());
    assert_eq!(
        allowed.result.command.evaluation.outcome,
        CommandEvaluationOutcome::ReturnedBool(false)
    );
    assert_eq!(allowed.result.command.stdout, b"abc");
    assert_eq!(allowed.result.command.stderr, b"abc");
    assert_eq!(allowed.publication_failure, None);
    let successful = resolved(&source.replace(" && false", ""));
    for (limit, expected) in [(4, None), (3, Some(Failure::StdoutLimit))] {
        let checked = execute_language_command_with_publication_policy(
            &successful,
            "line.run",
            &HostedCommandInput {
                arguments: vec!["🙂".into()],
                stdin: vec![],
            },
            50_000,
            HostedCommandBudget::default(),
            &HostedPublicationPolicy {
                max_stdout_bytes: Some(limit),
                max_stderr_bytes: Some(4),
                max_total_bytes: Some(8),
                ..base
            },
        )
        .unwrap();
        assert_eq!(checked.publication_failure, expected);
        if expected.is_none() {
            assert_eq!(
                checked.result.command.evaluation.outcome,
                CommandEvaluationOutcome::ReturnedBool(true)
            );
            assert_eq!(checked.result.command.stdout, "🙂".as_bytes());
            assert_eq!(checked.result.command.stderr, "🙂".as_bytes());
        } else {
            assert!(
                checked.result.command.stdout.is_empty()
                    && checked.result.command.stderr.is_empty()
            );
            assert!(matches!(
                checked.result.command.evaluation.outcome,
                CommandEvaluationOutcome::GuardError(_)
            ));
        }
    }
    let empty = execute_language_command_with_publication_policy(
        &program,
        "line.run",
        &HostedCommandInput {
            arguments: vec![String::new()],
            stdin: Vec::new(),
        },
        50_000,
        HostedCommandBudget::default(),
        &HostedPublicationPolicy {
            allow_stdout: false,
            allow_stderr: false,
            max_stdout_bytes: Some(0),
            max_stderr_bytes: Some(0),
            max_total_bytes: Some(0),
        },
    )
    .unwrap();
    assert!(empty.result.completed);
    assert_eq!(empty.publication_failure, None);
    for (policy, expected) in [
        (
            HostedPublicationPolicy {
                allow_stdout: false,
                ..base
            },
            Failure::StdoutDenied,
        ),
        (
            HostedPublicationPolicy {
                allow_stderr: false,
                ..base
            },
            Failure::StderrDenied,
        ),
        (
            HostedPublicationPolicy {
                max_stdout_bytes: Some(2),
                ..base
            },
            Failure::StdoutLimit,
        ),
        (
            HostedPublicationPolicy {
                max_stderr_bytes: Some(2),
                ..base
            },
            Failure::StderrLimit,
        ),
        (
            HostedPublicationPolicy {
                max_total_bytes: Some(5),
                ..base
            },
            Failure::TotalLimit,
        ),
    ] {
        let denied = run(&policy, HostedCommandBudget::default());
        assert_eq!(denied.publication_failure, Some(expected));
        assert!(!denied.result.completed);
        assert!(denied.result.command.stdout.is_empty());
        assert!(denied.result.command.stderr.is_empty());
        assert!(!format!("{:?}", denied.publication_failure).contains("abc"));
    }
    let mut budget = HostedCommandBudget::default();
    budget.invocation.stderr_write = EffectLimit {
        minimum: 0,
        maximum: Some(0),
    };
    let failed = run(
        &HostedPublicationPolicy {
            allow_stdout: false,
            ..base
        },
        budget,
    );
    assert!(failed.result.budget.failure.is_some());
    assert_eq!(failed.publication_failure, None);
    assert!(failed.result.command.stdout.is_empty());
    assert!(failed.result.command.stderr.is_empty());
}

#[test]
fn hosted_budget_rejects_bad_limits_and_unknown_scope_before_execution() {
    use semaprax::hosted_interpreter::{
        execute_language_command_budgeted, EffectLimit, HostedCommandBudget,
    };
    let program = resolved(SOURCE);
    let input = HostedCommandInput {
        arguments: Vec::new(),
        stdin: Vec::new(),
    };
    let mut bad = HostedCommandBudget::default();
    bad.invocation.stdout_write = EffectLimit {
        minimum: 2,
        maximum: Some(1),
    };
    assert!(execute_language_command_budgeted(&program, "line.run", &input, 50_000, bad).is_err());
    let mut bad = HostedCommandBudget::default();
    bad.functions
        .insert("missing.function".to_owned(), Default::default());
    assert!(execute_language_command_budgeted(&program, "line.run", &input, 50_000, bad).is_err());
    let bad = HostedCommandBudget {
        max_events: 257,
        ..Default::default()
    };
    assert!(execute_language_command_budgeted(&program, "line.run", &input, 50_000, bad).is_err());
}

const BUDGET_SOURCE: &str = r#"
module test.live_budget;
permit { process.args.read, process.stderr.write, process.stdin.read, process.stdout.write }
@id("line.run")
fn run() -> bool uses { process.args.read, process.stderr.write, process.stdin.read, process.stdout.write } {
    let count = args_len();
    let owned = stdin_read();
    let input = bytes_as_slice(owned);
    let view = byte_range(input, 0usize, byte_len(input));
    let err = stderr_append(view);
    let first = stdout_append(view);
    count == 0usize && first == err && (first == 1usize || stdout_append(view) == first)
}
@id("main") fn main() -> i64 { 0 }
"#;

// Each case is compiled once. The second input reaches one more output site.
// Status 1..4 denotes denial before the operation and 5..8 an unmet minimum.
fn budget_cases() -> Vec<(semaprax::hosted_interpreter::CommandEffectLimits, [u8; 2])> {
    use semaprax::hosted_interpreter::{CommandEffectLimits, EffectLimit};
    let exact = EffectLimit {
        minimum: 1,
        maximum: Some(1),
    };
    let zero = EffectLimit {
        minimum: 0,
        maximum: Some(0),
    };
    let mut cases = vec![];
    for (min, max, codes) in [
        (1, None, [0, 0]),
        (1, Some(1), [0, 3]),
        (2, None, [7, 0]),
        (0, Some(0), [3, 3]),
        (2, Some(2), [7, 0]),
        (u64::MAX, None, [7, 7]),
    ] {
        cases.push((
            CommandEffectLimits {
                arguments_read: exact,
                stdin_read: exact,
                stdout_write: EffectLimit {
                    minimum: min,
                    maximum: max,
                },
                stderr_write: exact,
            },
            codes,
        ));
    }
    for (i, codes) in [(0, [1, 1]), (1, [2, 2]), (3, [4, 4])] {
        let mut limits = CommandEffectLimits::default();
        match i {
            0 => limits.arguments_read = zero,
            1 => limits.stdin_read = zero,
            _ => limits.stderr_write = zero,
        }
        cases.push((limits, codes));
    }
    cases
}

#[test]
fn budgeted_line_compilation_rejects_impossible_limits_and_missing_entry() {
    use semaprax::hosted_interpreter::{CommandEffectLimits, EffectLimit};
    let program = resolved(BUDGET_SOURCE);
    let mut limits = CommandEffectLimits::default();
    for target in ["line.absent", "line.run"] {
        if target == "line.run" {
            limits.stdin_read = EffectLimit {
                minimum: 2,
                maximum: Some(1),
            };
        }
        assert!(codegen::emit_hir_c_with_line_command_budget(&program, target, &limits).is_err());
        assert!(semaprax::wasm::emit_line_command_budget(&program, target, &limits).is_err());
        let (_, policy, _) = policy_cases().remove(0);
        assert!(
            codegen::emit_hir_c_with_line_command_policy(&program, target, &limits, &policy)
                .is_err()
        );
        assert!(
            semaprax::wasm::emit_line_command_policy(&program, target, &limits, &policy).is_err()
        );
    }
    let old = codegen::emit_hir_c_with_line_command_io(&program, "line.run").unwrap();
    assert!(!old.contains("spx_line_charge_v1"));
}

#[test]
fn native_budgeted_commands_match_hosted_charges_and_publication() {
    use semaprax::hosted_interpreter::{execute_language_command_budgeted, HostedCommandBudget};
    if !crate::backend_tools::command_available("clang") {
        return;
    }
    let program = resolved(BUDGET_SOURCE);
    for (limits, codes) in budget_cases() {
        let c =
            codegen::emit_hir_c_with_line_command_budget(&program, "line.run", &limits).unwrap();
        for opt in ["-O0", "-O2"] {
            let binary = crate::backend::Binary::program("line_budget", &c, Some(opt));
            for (input, code) in [b"x".as_slice(), b"yz"].into_iter().zip(codes) {
                let hosted = execute_language_command_budgeted(
                    &program,
                    "line.run",
                    &HostedCommandInput {
                        arguments: vec![],
                        stdin: input.to_vec(),
                    },
                    50000,
                    HostedCommandBudget {
                        invocation: limits.clone(),
                        ..Default::default()
                    },
                )
                .unwrap();
                let (out, written) = piped_command::run(&mut binary.command(), input);
                written.unwrap();
                assert_eq!(
                    out.status.code(),
                    Some(if code == 0 { 0 } else { 2 }),
                    "{opt} {limits:?} {code}: {out:?}"
                );
                assert_eq!(out.stdout, hosted.command.stdout);
                if code == 0 {
                    assert_eq!(out.stderr, input);
                    assert_eq!(
                        out.stdout,
                        if input.len() == 1 {
                            input.to_vec()
                        } else {
                            input.repeat(2)
                        }
                    );
                } else {
                    assert!(out.stdout.is_empty() && hosted.command.stderr.is_empty());
                    assert_eq!(
                        String::from_utf8(out.stderr).unwrap(),
                        format!("SEMAPRAX language command failed\n  language status semaprax.status.v1/semaprax.command-budget.v1/{code}\n")
                    );
                }
            }
        }
    }
}

#[test]
fn wasm_budgeted_commands_reset_charge_and_discard_on_repeated_calls() {
    if !crate::backend_tools::command_available("node") {
        return;
    }
    let program = resolved(BUDGET_SOURCE);
    let root = crate::temp_dir::TempDir::new("line-budget");
    let path = root.path().join("app.wasm");
    for (limits, codes) in budget_cases() {
        let wasm = semaprax::wasm::emit_line_command_budget(&program, "line.run", &limits).unwrap();
        std::fs::write(&path, wasm).unwrap();
        let result = std::process::Command::new("node")
            .args([
                "--disable-wasm-trap-handler",
                "--input-type=module",
                "-e",
                include_str!("line_budget.mjs"),
            ])
            .arg(&path)
            .args(codes.map(|n| n.to_string()))
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{limits:?} {}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(result.stdout, b"checked\n");
    }
}

// Policy statuses follow ordinary budget statuses in the existing marker.
fn policy_cases() -> Vec<(
    semaprax::hosted_interpreter::CommandEffectLimits,
    semaprax::hosted_interpreter::HostedPublicationPolicy,
    [u8; 2],
)> {
    use semaprax::hosted_interpreter::{CommandEffectLimits, HostedPublicationPolicy};
    let limits = CommandEffectLimits::default();
    let allowed = HostedPublicationPolicy {
        allow_stdout: true,
        allow_stderr: true,
        max_stdout_bytes: Some(4),
        max_stderr_bytes: Some(2),
        max_total_bytes: Some(6),
    };
    let mut cases = vec![
        (limits.clone(), allowed, [0, 0]),
        (
            limits.clone(),
            HostedPublicationPolicy {
                max_stdout_bytes: Some(1),
                max_stderr_bytes: Some(1),
                max_total_bytes: Some(2),
                ..allowed
            },
            [0, 11],
        ),
        (
            limits.clone(),
            HostedPublicationPolicy {
                allow_stdout: false,
                ..allowed
            },
            [9, 9],
        ),
        (
            limits.clone(),
            HostedPublicationPolicy {
                allow_stderr: false,
                ..allowed
            },
            [10, 10],
        ),
        (
            limits.clone(),
            HostedPublicationPolicy {
                max_stdout_bytes: Some(0),
                ..allowed
            },
            [11, 11],
        ),
        (
            limits.clone(),
            HostedPublicationPolicy {
                max_stderr_bytes: Some(0),
                ..allowed
            },
            [12, 12],
        ),
        (
            limits.clone(),
            HostedPublicationPolicy {
                max_total_bytes: Some(2),
                ..allowed
            },
            [0, 13],
        ),
        (
            limits.clone(),
            HostedPublicationPolicy {
                allow_stdout: false,
                allow_stderr: false,
                max_stdout_bytes: Some(0),
                max_stderr_bytes: Some(0),
                max_total_bytes: Some(0),
            },
            [9, 9],
        ),
        (
            limits.clone(),
            HostedPublicationPolicy {
                allow_stdout: true,
                allow_stderr: false,
                max_stdout_bytes: Some(0),
                ..allowed
            },
            [10, 10],
        ),
        (
            limits.clone(),
            HostedPublicationPolicy {
                max_stdout_bytes: Some(usize::MAX),
                max_stderr_bytes: Some(usize::MAX),
                max_total_bytes: Some(usize::MAX),
                ..allowed
            },
            [0, 0],
        ),
    ];
    let mut maximum = limits.clone();
    maximum.stdout_write.maximum = Some(0);
    cases.push((
        maximum,
        HostedPublicationPolicy {
            allow_stdout: false,
            ..allowed
        },
        [3, 3],
    ));
    let mut minimum = limits;
    minimum.stdout_write.minimum = 2;
    cases.push((
        minimum,
        HostedPublicationPolicy {
            allow_stdout: false,
            ..allowed
        },
        [7, 9],
    ));
    cases
}

fn assert_hosted_policy_case(
    program: &hir::ResolvedProgram,
    limits: &semaprax::hosted_interpreter::CommandEffectLimits,
    policy: &semaprax::hosted_interpreter::HostedPublicationPolicy,
    input: &[u8],
    code: u8,
) -> semaprax::hosted_interpreter::HostedPolicyCommandResult {
    use semaprax::hosted_interpreter::{
        execute_language_command_with_publication_policy, BudgetFailureKind, CommandEffect,
        HostedCommandBudget, HostedPublicationFailure as Failure,
    };
    let result = execute_language_command_with_publication_policy(
        program,
        "line.run",
        &HostedCommandInput {
            arguments: vec![],
            stdin: input.to_vec(),
        },
        50_000,
        HostedCommandBudget {
            invocation: limits.clone(),
            ..Default::default()
        },
        policy,
    )
    .unwrap();
    let expected = match code {
        9 => Some(Failure::StdoutDenied),
        10 => Some(Failure::StderrDenied),
        11 => Some(Failure::StdoutLimit),
        12 => Some(Failure::StderrLimit),
        13 => Some(Failure::TotalLimit),
        _ => None,
    };
    assert_eq!(result.publication_failure, expected);
    if code == 3 || code == 7 {
        let failure = result.result.budget.failure.as_ref().unwrap();
        assert_eq!(failure.effect, CommandEffect::StdoutWrite);
        assert_eq!(
            failure.kind,
            if code == 3 {
                BudgetFailureKind::Maximum
            } else {
                BudgetFailureKind::Minimum
            }
        );
    } else {
        assert!(result.result.budget.failure.is_none());
    }
    if code == 0 {
        assert!(result.result.completed);
        assert_eq!(
            result.result.command.evaluation.outcome,
            CommandEvaluationOutcome::ReturnedBool(true)
        );
        assert_eq!(
            result.result.command.stdout,
            if input.len() == 1 {
                input.to_vec()
            } else {
                input.repeat(2)
            }
        );
        assert_eq!(result.result.command.stderr, input);
    } else {
        assert!(!result.result.completed);
        assert!(result.result.command.stdout.is_empty());
        assert!(result.result.command.stderr.is_empty());
    }
    result
}

#[test]
fn native_policy_transcripts_match_hosted_at_o0_and_o2() {
    if !crate::backend_tools::command_available("clang") {
        return;
    }
    let program = resolved(BUDGET_SOURCE);
    for (limits, policy, codes) in policy_cases() {
        let c =
            codegen::emit_hir_c_with_line_command_policy(&program, "line.run", &limits, &policy)
                .unwrap();
        for opt in ["-O0", "-O2"] {
            let binary = crate::backend::Binary::program("line_policy", &c, Some(opt));
            for (input, code) in [b"x".as_slice(), b"yz"].into_iter().zip(codes) {
                let hosted = assert_hosted_policy_case(&program, &limits, &policy, input, code);
                let (out, written) = piped_command::run(&mut binary.command(), input);
                written.unwrap();
                assert_eq!(
                    out.status.code(),
                    Some(if code == 0 { 0 } else { 2 }),
                    "{opt} {limits:?} {policy:?}"
                );
                assert_eq!(out.stdout, hosted.result.command.stdout);
                if code == 0 {
                    assert_eq!(out.stderr, hosted.result.command.stderr);
                } else {
                    assert_eq!(
                        String::from_utf8(out.stderr).unwrap(),
                        format!("SEMAPRAX language command failed\n  language status semaprax.status.v1/semaprax.command-budget.v1/{code}\n")
                    );
                }
            }
        }
    }
}

// The process adapter intentionally translates every failure to exit 2.
// Its documented runner hook lets the test inspect the actual semantic result
// before forwarding it to the unmodified adapter.
#[test]
fn native_policy_semantic_status_precedes_the_generic_exit_code() {
    if !crate::backend_tools::command_available("clang") {
        return;
    }
    let program = resolved(BUDGET_SOURCE);
    for (limits, policy, [short, long]) in policy_cases() {
        let c =
            codegen::emit_hir_c_with_line_command_policy(&program, "line.run", &limits, &policy)
                .unwrap();
        let marker = "#ifndef SPX_LANGUAGE_COMMAND_RUN_V1";
        assert_eq!(c.matches(marker).count(), 1);
        let hook = format!(
            r#"
static int observe_policy(const struct spx_language_command_input_v1 *input,
                          struct spx_language_command_result_v1 *result) {{
    int ok = spx_language_command_run_v1(input, result);
    uint32_t expected = input->stdin_snapshot.len == 1 ? {short}U : {long}U;
    if (!ok || result->status_code != expected ||
        result->semantic_success != (expected == 0)) abort();
    if (expected && (result->stdout_length || result->stderr_length ||
        memcmp(result->status_domain, "semaprax.command-budget.v1",
               sizeof("semaprax.command-budget.v1")) != 0)) abort();
    return ok;
}}
#define SPX_LANGUAGE_COMMAND_RUN_V1 observe_policy
"#
        );
        let observed = c.replacen(marker, &(hook + marker), 1);
        let binary = crate::backend::Binary::program("policy_status", &observed, Some("-O0"));
        for (input, code) in [b"x".as_slice(), b"yz"].into_iter().zip([short, long]) {
            let (out, written) = piped_command::run(&mut binary.command(), input);
            written.unwrap();
            assert_eq!(
                out.status.code(),
                Some(if code == 0 { 0 } else { 2 }),
                "{policy:?}"
            );
        }
    }
}

#[test]
fn wasm_policy_transcripts_match_hosted_and_recover_on_repeated_calls() {
    if !crate::backend_tools::command_available("node") {
        return;
    }
    let program = resolved(BUDGET_SOURCE);
    let root = crate::temp_dir::TempDir::new("line-policy");
    let path = root.path().join("app.wasm");
    for (limits, policy, codes) in policy_cases() {
        for (input, code) in [b"x".as_slice(), b"yz"].into_iter().zip(codes) {
            assert_hosted_policy_case(&program, &limits, &policy, input, code);
        }
        let wasm = semaprax::wasm::emit_line_command_policy(&program, "line.run", &limits, &policy)
            .unwrap();
        std::fs::write(&path, wasm).unwrap();
        let result = std::process::Command::new("node")
            .args([
                "--disable-wasm-trap-handler",
                "--input-type=module",
                "-e",
                include_str!("line_budget.mjs"),
            ])
            .arg(&path)
            .args(codes.map(|n| n.to_string()))
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{limits:?} {policy:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(result.stdout, b"checked\n");
    }
}
