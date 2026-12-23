//! Tests that declare their inputs (docs/PROJECT-TEST-CASES-V1.md).
use super::native_test::{NativeFixture, MANIFEST};
use super::*;
use serde_json::Value;

const PERMITS: &str = "fs.read, fs.write, process.args.read, process.environment.read, process.stderr.write, process.stdin.read, process.stdout.write";

/// Functions that use every channel, then `test`.
fn source(test: &str) -> String {
    FUNCTIONS.replace("PERMITS", PERMITS) + test
}

const FUNCTIONS: &str = r#"module app.main;

permit { PERMITS }

@id("app.main")
fn main() -> i64
{
    0
}

@id("app.copy")
fn copy() -> bool
    uses { fs.read, fs.write }
{
    let from = "in/a.txt";
    let source = str_as_bytes(string_as_str(from));
    let data = file_read(source, byte_len(source), 64usize);
    let to = "out/b.txt";
    let target = str_as_bytes(string_as_str(to));
    let bytes = bytes_as_slice(data);
    let written = file_write_new(target, byte_len(target), bytes, byte_len(bytes));
    let again = file_read_text(string_as_str(to));
    let text = file_read_text(string_as_str(from));
    written == 5usize && again == text
}

@id("app.report")
fn report() -> bool
    uses { process.args.read, process.environment.read, process.stdin.read, process.stdout.write, process.stderr.write }
{
    let input = stdin_read();
    let bytes = bytes_as_slice(input);
    let argument = arg_utf8(1usize);
    let shown = stdout_append(bytes) + stdout_append(str_as_bytes(argument));
    let name = env_name_utf8(0usize);
    let value = env_value_utf8(1usize);
    let noted = stderr_append(str_as_bytes(name)) + stderr_append(str_as_bytes(value));
    args_len() == 2usize && env_len() == 2usize && shown > 0usize && noted > 0usize
}

"#;

const PASSING: &str = r#"@id("app.test_all")
@given_file("in/a.txt", "a\"\n\\b")
@given_env("ZED", "last")
@given_env("ALPHA", "first")
@given_stdin("typed ")
@given_args("--flag", "é")
@expect_stdout("typed é")
@expect_stderr("ALPHAlast")
@expect_file("out/b.txt", "a\"\n\\b")
fn test_all() -> i64
    uses { fs.read, fs.write, process.args.read, process.environment.read, process.stderr.write, process.stdin.read, process.stdout.write }
{
    if copy() && report() { 0 } else { 1 }
}
"#;

fn run(fixture: &temp_dir::TempDir, text: &str, more: &[&str]) -> (Option<i32>, Value, String) {
    std::fs::write(fixture.join("case.spx"), text).unwrap();
    let arguments = [&["test", "case.spx", "--json"], more].concat();
    let output = cli(fixture, &arguments);
    let report = serde_json::from_slice(&output.stdout).unwrap_or(Value::Null);
    let text = format!("{}{}", stdout(&output), stderr(&output));
    (output.status.code(), report, text)
}

/// Both engines give the same report apart from the target's name.
fn on_both(fixture: &temp_dir::TempDir, text: &str) -> Value {
    let (code, mut interpreted, shown) = run(fixture, text, &[]);
    assert_ne!(interpreted, Value::Null, "{shown}");
    assert_eq!(interpreted["target"], "interpreter");
    if cfg!(unix) {
        let (native_code, mut native, shown) = run(fixture, text, &["--target", "native"]);
        assert_ne!(native, Value::Null, "{shown}");
        assert_eq!(native["target"], "native");
        native["target"] = Value::Null;
        interpreted["target"] = Value::Null;
        assert_eq!(native, interpreted);
        assert_eq!(native_code, code);
    }
    assert_eq!(code == Some(0), interpreted["passed"] == true);
    interpreted
}

#[test]
fn declared_inputs_answer_every_channel_and_capture_writes_on_both_engines() {
    let fixture = temp_dir::TempDir::new_canonical("declared-inputs-all");
    let report = on_both(&fixture, &source(PASSING));
    assert_eq!(report["schema"], "semaprax.declared-input-tests.v1");
    let test = &report["tests"][0];
    assert_eq!(test["stable_id"], "app.test_all", "{report}");
    assert_eq!(test["passed"], true, "{report}");
    assert_eq!(test["stdout"], "typed é");
    assert_eq!(test["files"][0]["path"], "out/b.txt");
    assert_eq!(test["files"][0]["text"], "a\"\n\\b");
    assert!(
        !fixture.join("out").exists(),
        "a captured write reached the disk"
    );
}

#[test]
fn declared_inputs_name_an_unlisted_read_and_never_open_the_real_file() {
    let fixture = temp_dir::TempDir::new_canonical("declared-inputs-unlisted");
    std::fs::create_dir(fixture.join("in")).unwrap();
    std::fs::write(fixture.join("in/a.txt"), "real!").unwrap();
    let test = |attribute: &str| {
        source(&format!(
            "@id(\"app.test_copy\")\n{attribute}\nfn test_copy() -> i64\n    uses {{ fs.read, fs.write }}\n{{\n    if copy() {{ 0 }} else {{ 1 }}\n}}\n"
        ))
    };
    // The file is on disk, so opening it would let the first test pass.
    let report = on_both(&fixture, &test("@given_file(\"in/other.txt\", \"other\")"));
    let row = &report["tests"][0];
    assert_eq!(row["outcome"], "undeclared_read", "{report}");
    let failure = row["failure"].as_str().unwrap();
    assert!(
        failure.contains("undeclared file \"in/a.txt\""),
        "{failure}"
    );
    // The declared text wins over the file at the same path.
    let report = on_both(
        &fixture,
        &test("@given_file(\"in/a.txt\", \"faked\")\n@expect_file(\"out/b.txt\", \"faked\")"),
    );
    assert_eq!(report["passed"], true, "{report}");
    assert_eq!(
        std::fs::read(fixture.join("in/a.txt")).unwrap(),
        b"real!".to_vec()
    );
    assert!(!fixture.join("out").exists());
}

#[test]
fn declared_inputs_native_program_has_no_call_that_reaches_the_host() {
    let text = source(PASSING);
    let program = semaprax::check(&text, "case.spx").unwrap();
    let tests = semaprax::declared_inputs::tests(&program, false).unwrap();
    let resolved = semaprax::hir::resolve(&program).unwrap();
    let c = semaprax::declared_inputs::emit_native(&resolved, &tests[0]).unwrap();
    for call in [
        "open(",
        "openat(",
        "fopen(",
        "read(0",
        "getenv",
        "**environ",
        "environ;",
        "argv",
        "stdin)",
        "unlink(",
        "<fcntl.h>",
        "<unistd.h>",
    ] {
        assert!(!c.contains(call), "the program contains `{call}`");
    }
}

/// Build and run one emitted test program, and read its report.
fn run_declared(c: &str) -> semaprax::declared_inputs::TestRun {
    let directory = temp_dir::TempDir::new("declared-clock");
    let path = directory.join(format!("case{}", std::env::consts::EXE_SUFFIX));
    semaprax::codegen::compile_native_executable(c, &path).unwrap();
    let output = std::process::Command::new(&path).output().unwrap();
    semaprax::declared_inputs::native_run(&output.stdout, &output.status.to_string())
}

/// A runner fixes the time; without one, a test that reads it is refused.
#[test]
fn declared_inputs_take_a_fixed_time_from_the_runner_on_both_engines() {
    use semaprax::declared_inputs::{emit_native, interpret, tests, tests_at, TestOutcome};
    const TIME: i64 = 1_700_000_000_123;
    let source = r#"module app.main;

permit { clock.read, process.stdout.write }

@id("app.main")
fn main() -> i64
{
    0
}

@id("app.age")
fn age(born: i64) -> i64
    uses { clock.read }
{
    clock_read() - born
}

@id("app.test_age")
fn test_age() -> i64
    uses { clock.read, process.stdout.write }
{
    let first = clock_read();
    println(string_from_i64(first));
    if first == clock_read() { age(1700000000000) - 123 } else { 1 }
}

@id("app.test_timeless")
fn test_timeless() -> i64
{
    0
}
"#;
    let program = semaprax::parse(source, std::path::Path::new("clock.spx")).unwrap();
    let resolved = semaprax::hir::resolve(&program).unwrap();
    let refused = tests(&program, false).unwrap_err();
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert_eq!(refused[0].code, "SPX-P131");
    assert!(refused[0].message.contains("`clock.read`"), "{refused:?}");
    assert!(tests_at(&program, false, -1).unwrap_err()[0]
        .message
        .contains("must be between 0 and"));

    for (time, result) in [(TIME, 0), (TIME + 1, 1)] {
        let selected = tests_at(&program, false, time).unwrap();
        assert_eq!(selected.len(), 2);
        let interpreted = interpret(&resolved, &selected[0], 10_000).unwrap();
        assert_eq!(interpreted.outcome, TestOutcome::Returned(result));
        assert_eq!(interpreted.stdout, format!("{time}\n").as_bytes());
        let timeless = interpret(&resolved, &selected[1], 10_000).unwrap();
        assert_eq!(selected[1].failure(&timeless), None);

        for (test, expected) in selected.iter().zip([&interpreted, &timeless]) {
            let c = emit_native(&resolved, test).unwrap();
            assert!(!c.contains("timespec_get") && !c.contains("time.h"));
            assert_eq!(&run_declared(&c), expected);
        }
    }
}

#[test]
fn declared_inputs_report_a_wrong_expectation() {
    let fixture = temp_dir::TempDir::new_canonical("declared-inputs-expect");
    for (from, to, message) in [
        (
            "@expect_stdout(\"typed é\")",
            "@expect_stdout(\"other\")",
            "stdout is \"typed é\", expected \"other\"",
        ),
        (
            "@expect_file(\"out/b.txt\", \"a\\\"\\n\\\\b\")",
            "@expect_file(\"out/c.txt\", \"\")",
            "the test did not write `out/c.txt`",
        ),
        ("{ 0 } else { 1 }", "{ 7 } else { 1 }", "returned 7"),
        (
            "@given_file(\"in/a.txt\"",
            "@given_file(\"out/b.txt\", \"\")\n@given_file(\"in/a.txt\"",
            "failed with `semaprax.filesystem.v1` status 3",
        ),
        (
            "@given_args(\"--flag\", \"é\")",
            "@given_args()",
            "failed with `semaprax.command-input.v1` status 1",
        ),
    ] {
        assert!(PASSING.contains(from), "{from}");
        let report = on_both(&fixture, &source(&PASSING.replace(from, to)));
        assert_eq!(report["tests"][0]["failure"], message, "{report}");
    }
}

#[test]
fn declared_inputs_are_checked_against_the_test_and_kept_by_fmt() {
    let text = source(PASSING);
    let program = semaprax::check(&text, "case.spx").unwrap();
    let canonical = semaprax::format::canonical(&program);
    let again = semaprax::check(&canonical, "case.spx").unwrap();
    assert_eq!(semaprax::format::canonical(&again), canonical);
    assert!(canonical.contains(
        "@id(\"app.test_all\")\n@given_file(\"in/a.txt\", \"a\\\"\\n\\\\b\")\n@given_env(\"ZED\", \"last\")\n"
    ), "{canonical}");
    let items = |program: &semaprax::ast::Program| {
        let test = program
            .functions
            .iter()
            .find(|item| item.name == "test_all");
        test.unwrap()
            .test_inputs()
            .unwrap()
            .items
            .iter()
            .map(|item| (item.kind, item.values.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(items(&program), items(&again));

    for (from, to, message) in [
        (
            "@given_stdin(\"typed \")\n",
            "",
            "declares no `@given_stdin`",
        ),
        (
            "@given_stdin(\"typed \")",
            "@given_stdin(\"a\")\n@given_stdin(\"b\")",
            "this `@given_stdin` is declared twice",
        ),
        ("in/a.txt", "../a.txt", "is not a relative path"),
        (
            "@given_args(\"--flag\", \"é\")",
            "@given_args(1)",
            "takes only string literals",
        ),
        (
            "@given_env(\"ZED\", \"last\")",
            "@given_env(\"ZED\")",
            "write this attribute as",
        ),
        (
            "fn test_all",
            "fn check_all",
            "only a test function can declare inputs",
        ),
        (
            "process.stdin.read, process.stdout.write }",
            "process.stdout.write }",
            "`@given_stdin` needs `process.stdin.read`",
        ),
    ] {
        assert!(PASSING.contains(from), "{from}");
        let error = semaprax::parse(&source(&PASSING.replace(from, to)), "case.spx").unwrap_err();
        assert_eq!(error.code, "SPX-P131", "{error:?}");
        assert!(error.message.contains(message), "{error:?}");
    }
    for (attributes, code) in [
        ("@given_stdin(\"a\")\n@id(\"app.r\")\n", "SPX-P131"),
        ("@id(\"app.r\")\n@given_stdin(\"a\")\n", "SPX-P131"),
        ("@id(\"app.r\")\n@given_clock(\"a\")\n", "SPX-P102"),
    ] {
        let text = format!("module app.r;\n{attributes}record R {{ @id(\"app.r.x\") x: i64, }}\n@id(\"app.main\")\nfn main() -> i64\n{{\n    0\n}}\n");
        assert_eq!(semaprax::parse(&text, "r.spx").unwrap_err().code, code);
    }
}

#[test]
fn declared_inputs_refuse_operations_without_an_answer() {
    let fixture = temp_dir::TempDir::new_canonical("declared-inputs-refused");
    let text = source(PASSING).replace(
        "@id(\"app.report\")",
        "@id(\"app.size\")\nfn size() -> usize\n    uses { fs.read }\n{\n    let name = \"a\";\n    file_stat(str_as_bytes(string_as_str(name)), 1usize)\n}\n\n@id(\"app.report\")",
    );
    for target in [&[][..], &["--target", "native"]] {
        let (code, _, shown) = run(&fixture, &text, target);
        assert_eq!(code, Some(1));
        assert!(shown.contains("SPX-F118"), "{shown}");
        assert!(shown.contains("`file_stat` in `app.size`"), "{shown}");
    }
}

#[test]
fn a_source_command_project_runs_declared_inputs_on_both_engines() {
    let manifest = MANIFEST.replace("[dependencies]\nstd.int.decimal = \"=0.1.0\"\n\n", "");
    let app = r#"module decimal.command;
permit { fs.read, process.args.read, process.stderr.write, process.stdout.write }
@id("decimal.command.show")
fn show() -> bool uses { fs.read, process.args.read, process.stdout.write }
{
    let path = arg_utf8(0usize);
    let text = file_read_text(path);
    let view = string_as_str(text);
    stdout_write(str_as_bytes(view)) > 0usize
}
@id("decimal.command.main")
fn main() -> i64 uses { fs.read, process.args.read, process.stderr.write, process.stdout.write }
{
    if args_len() == 1usize {
        if show() { 0 } else { 1 }
    } else {
        let usage = "nothing to show";
        let view = string_as_str(usage);
        let ignored = stderr_write(str_as_bytes(view));
        1
    }
}
"#;
    let tests = r#"module decimal.tests;
use function @id("decimal.command.show") from decimal.command as show;
permit { fs.read, process.args.read, process.stdout.write }
@id("decimal.tests.main") fn main() -> i64 { 0 }
@id("decimal.tests.test_plain") fn test_plain() -> i64 { 0 }
@id("decimal.tests.test_show")
@given_args("app.spx")
@given_file("app.spx", "declared")
@expect_stdout("declared")
fn test_show() -> i64 uses { fs.read, process.args.read, process.stdout.write } { if show() { 0 } else { 1 } }
"#;
    let fixture = NativeFixture::with_project("declared-inputs", &manifest, app, tests);
    let mut reports = Vec::new();
    for target in [
        &["test", "--json"][..],
        &["test", "--json", "--target", "native"],
    ] {
        if cfg!(windows) && target.len() > 2 {
            continue;
        }
        let output = fixture.cli(target);
        let shown = format!("{}{}", stdout(&output), stderr(&output));
        assert_eq!(output.status.code(), Some(0), "{shown}");
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["tests"].as_array().unwrap().len(), 3, "{report}");
        reports.push(report["tests"].clone());
    }
    assert!(reports.windows(2).all(|pair| pair[0] == pair[1]));
    fixture.scratch_empty();
    let selected = fixture.cli(&["test", "--case", "decimal.tests.test_show", "--json"]);
    assert_eq!(selected.status.code(), Some(1));
    assert!(
        stdout(&selected).contains("SPX-F118"),
        "{}",
        stdout(&selected)
    );
}
