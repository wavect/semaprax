//! Functions without `@id` (#2878): `semaprax run` calls them on the reference
//! interpreter with the result native C11 and Core Wasm produce. Selecting,
//! recording or exporting a function still needs its explicit identity.

use super::copy_try_engines::{engines_fail, engines_return};
use crate::probes::{run_cli, write_corpus};
use semaprax::interpreter::{contract_trace, failure_site, interpret, InterpreterOptions};

const CORPUS: &str = r#"module test.automatic_callees;

fn add_one(value: i64) -> i64
{
    value + 1
}

fn even(value: i64) -> bool
{
    if value == 0 { true } else { odd(value - 1) }
}

fn odd(value: i64) -> bool
{
    if value == 0 { false } else { even(value - 1) }
}

fn pick<T>(left: T, right: T, first: bool) -> T
{
    if first { left } else { right }
}

@id("auto.explicit")
fn explicit(value: i64) -> i64
{
    add_one(value) * 10
}

fn guarded(value: i64) -> i64
    requires value > 0
{
    100 / (value - 1)
}
"#;

fn program(expression: &str) -> String {
    format!("{CORPUS}\n@id(\"app.main\")\nfn main() -> i64\n{{\n    {expression}\n}}\n")
}

fn stdout(source: &str, native: bool) -> String {
    let output = run_cli(source, "automatic-callees", native);
    assert!(
        output.status.success(),
        "native={native}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

#[test]
fn automatic_callees_agree_on_every_engine() {
    for (expression, expected) in [
        ("add_one(1)", 2),
        // Reached through an explicit function, and through mutual recursion.
        ("explicit(3)", 40),
        ("if even(7) { 1 } else { 2 }", 2),
        ("pick<i64>(add_one(4), 9, true)", 5),
        ("guarded(5)", 25),
    ] {
        engines_return(&program(expression), expression, expected);
    }
}

#[test]
fn a_failure_inside_an_automatic_callee_keeps_its_status() {
    engines_fail(
        &program("guarded(1)"),
        "guarded(1)",
        "semaprax.arithmetic.v1",
        4,
        "invalid division",
    );
    engines_fail(
        &program("guarded(0)"),
        "guarded(0)",
        "semaprax.contract.v1",
        1,
        "requires value > 0",
    );
}

#[test]
fn a_file_without_any_identity_runs() {
    let source = program("add_one(41)").replace("@id(\"app.main\")\n", "");
    assert_eq!(stdout(&source, false), "42");
    if crate::backend_tools::command_available("clang") {
        assert_eq!(stdout(&source, true), "42");
    }
}

#[test]
fn string_stdout_and_command_programs_call_automatic_functions() {
    let text = "module t;\nfn twice(text: string) -> string\n{\n    string_concat(text, \"abc\")\n}\nfn main() -> i64\n{\n    let text = twice(\"abc\");\n    string_len(text)\n}\n";
    let output = "module t;\npermit { process.stdout.write }\nfn say(n: i64) -> i64\n    uses { process.stdout.write }\n{\n    let text = \"hi\";\n    let written = stdout_write(str_as_bytes(string_as_str(text)));\n    n\n}\nfn main() -> i64\n    uses { process.stdout.write }\n{\n    say(0)\n}\n";
    let command = output
        .replace("permit { process", "permit { process.args.read, process")
        .replace(
            "fn main() -> i64\n    uses { process",
            "fn count() -> usize\n    uses { process.args.read }\n{\n    args_len()\n}\nfn main() -> i64\n    uses { process.args.read, process",
        )
        .replace("say(0)", "if count() == 0usize { say(0) } else { 1 }");
    for (name, source, expected) in [
        ("text", text, "6"),
        ("stdout", output, "hi0"),
        ("command", command.as_str(), "hi"),
    ] {
        assert_eq!(stdout(source, false), expected, "{name}");
        // The native runner has no profile for these two output programs.
        if name == "text" && crate::backend_tools::command_available("clang") {
            assert_eq!(stdout(source, true), expected, "{name}");
        }
    }
}

/// These routes name functions by identity, so an automatic one is refused.
#[test]
fn routes_that_record_an_identity_keep_the_refusal() {
    let options = InterpreterOptions::default();
    let (_dir, path) = write_corpus(&program("guarded(0)"));
    for selection in ["guarded", "auto:test.automatic_callees.guarded"] {
        let errors = interpret(&path, selection, &["1".to_owned()], &options).unwrap_err();
        assert_eq!(errors[0].code, "SPX-F102", "{errors:?}");
        assert!(
            errors[0].message.contains("automatic_identity"),
            "{errors:?}"
        );
    }
    for errors in [
        failure_site::run(&path, "app.main", &[], &options)
            .map(|_| ())
            .unwrap_err(),
        contract_trace::run(&path, "app.main", &options)
            .map(|_| ())
            .unwrap_err(),
    ] {
        assert_eq!(errors[0].code, "SPX-F102", "{errors:?}");
        assert!(
            errors[0].message.contains("unsupported_callee")
                && errors[0]
                    .message
                    .contains("function `guarded` has no `@id`"),
            "{errors:?}"
        );
        assert!(
            errors[0]
                .help
                .as_deref()
                .unwrap()
                .contains("@id(\"test.automatic_callees.guarded\")"),
            "{errors:?}"
        );
    }
    // The ordinary envelope names the selected function and no callee.
    let envelope = interpret(&path, "app.main", &[], &options)
        .unwrap()
        .envelope;
    assert!(!envelope.contains("auto:"), "{envelope}");
}
