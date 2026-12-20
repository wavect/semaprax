//! Small trusted driver for the opt-in hosted command budget API.
use semaprax::hosted_interpreter::{
    execute_language_command_budgeted, BudgetFailureKind, CommandEffect, CommandEffectLimits,
    EffectLimit, HostedCommandBudget, HostedCommandInput,
};
use semaprax::interpreter::CommandEvaluationOutcome;
use std::{env, fs, path::Path};

fn effect(value: CommandEffect) -> &'static str {
    match value {
        CommandEffect::ArgumentsRead => "arguments_read",
        CommandEffect::StdinRead => "stdin_read",
        CommandEffect::StdoutWrite => "stdout_write",
        CommandEffect::StderrWrite => "stderr_write",
    }
}
fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut output = String::new();
    for byte in bytes {
        write!(&mut output, "{byte:02x}").unwrap();
    }
    output
}
fn run() -> Result<(), String> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.len() != 4
        || args[0] != "--case"
        || args[2] != "--source"
        || !Path::new(&args[3]).is_absolute()
    {
        return Err("expected --case NAME --source ABSOLUTE_PATH".into());
    }
    let case = args[1].as_str();
    let mut budget = HostedCommandBudget {
        max_events: 16,
        ..Default::default()
    };
    let selected = match case {
        "exact" | "over" => EffectLimit {
            minimum: 0,
            maximum: Some(1),
        },
        "atmin" | "usercall" => EffectLimit {
            minimum: 1,
            maximum: None,
        },
        "both" => EffectLimit {
            minimum: 1,
            maximum: Some(1),
        },
        "zero" => EffectLimit {
            minimum: 0,
            maximum: Some(0),
        },
        "under" => EffectLimit {
            minimum: 2,
            maximum: None,
        },
        "two" => EffectLimit {
            minimum: 0,
            maximum: Some(2),
        },
        _ => return Err("unknown case".into()),
    };
    if case == "usercall" {
        let mut helper = CommandEffectLimits::default();
        helper.stdout_write = selected;
        budget.functions.insert("demo.helper".to_owned(), helper);
    } else {
        budget.invocation.stdout_write = selected;
    }
    let source = fs::read_to_string(&args[3]).map_err(|_| "source unavailable")?;
    let ast = semaprax::check(&source, &args[3]).map_err(|_| "source check refused")?;
    let program = semaprax::hir::resolve(&ast).map_err(|_| "resolution refused")?;
    let input = HostedCommandInput {
        arguments: Vec::new(),
        stdin: b"A\n".to_vec(),
    };
    let result = execute_language_command_budgeted(&program, "demo.run", &input, 50_000, budget)
        .map_err(|_| "hosted evaluation refused")?;
    let outcome = match &result.command.evaluation.outcome {
        CommandEvaluationOutcome::ReturnedBool(true) => "returned_true",
        CommandEvaluationOutcome::ReturnedBool(false) => "returned_false",
        CommandEvaluationOutcome::GuardError(_) if result.budget.failure.is_some() => {
            "budget_failure"
        }
        _ => return Err("unexpected execution outcome".into()),
    };
    let failure = if let Some(value) = &result.budget.failure {
        let kind = match value.kind {
            BudgetFailureKind::Maximum => "maximum",
            BudgetFailureKind::Minimum => "minimum",
            BudgetFailureKind::CounterOverflow => "overflow",
        };
        let scope = match value.function.as_deref() {
            None => "invocation",
            Some("demo.helper") => "demo.helper",
            _ => return Err("unexpected failure scope".into()),
        };
        format!("{{\"kind\":\"{kind}\",\"scope\":\"{scope}\",\"effect\":\"{}\",\"used\":{},\"limit\":{}}}", effect(value.effect), value.used, value.limit)
    } else {
        "null".into()
    };
    let events = result
        .budget
        .events
        .iter()
        .map(|event| {
            format!(
                "{{\"effect\":\"{}\",\"used\":{},\"denied\":{}}}",
                effect(event.effect),
                event.used,
                event.denied
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let used = result.budget.used;
    let show_limit = |limit: EffectLimit| {
        let maximum = limit
            .maximum
            .map_or_else(|| "null".to_owned(), |value| value.to_string());
        format!("{{\"minimum\":{},\"maximum\":{maximum}}}", limit.minimum)
    };
    let invocation = show_limit(result.budget.limits.invocation.stdout_write);
    let helper = result
        .budget
        .limits
        .functions
        .get("demo.helper")
        .map_or_else(
            || "null".to_owned(),
            |limits| show_limit(limits.stdout_write),
        );
    println!("{{\"schema\":\"semaprax.hosted-budget-comparison-driver.v1\",\"case\":\"{case}\",\"entry\":\"{}\",\"completed\":{},\"outcome\":\"{outcome}\",\"policy\":{{\"invocation\":{invocation},\"helper\":{helper}}},\"used\":[{},{},{},{}],\"failure\":{failure},\"stdout_hex\":\"{}\",\"stderr_hex\":\"{}\",\"events\":[{events}],\"dropped\":{},\"truncated\":{}}}",
        result.entry_id, result.completed, used[0], used[1], used[2], used[3],
        hex(&result.command.stdout), hex(&result.command.stderr), result.budget.dropped_events, result.budget.events_truncated);
    Ok(())
}
fn main() {
    if let Err(message) = run() {
        eprintln!("hosted comparison refused: {message}");
        std::process::exit(1);
    }
}
