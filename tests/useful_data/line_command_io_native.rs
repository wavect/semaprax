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
        assert_eq!(overflow.stderr, b"SEMAPRAX language command failed\n");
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
    let mut helper = semaprax::hosted_interpreter::CommandEffectLimits::default();
    helper.stdout_write = EffectLimit {
        minimum: 1,
        maximum: Some(1),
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
