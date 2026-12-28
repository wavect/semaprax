//! Tests that declare their inputs (docs/PROJECT-TEST-CASES-V1.md).
use super::native_test::{NativeFixture, MANIFEST};
use super::*;
use serde_json::Value;

#[path = "declared_inputs/clock_calls.rs"]
mod clock_calls;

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

/// Every engine gives the same report apart from the target's name.
pub(super) fn on_all(fixture: &temp_dir::TempDir, text: &str) -> Value {
    let (code, mut interpreted, shown) = run(fixture, text, &[]);
    assert_ne!(interpreted, Value::Null, "{shown}");
    assert_eq!(interpreted["target"], "interpreter");
    interpreted["target"] = Value::Null;
    for target in ["wasm", "native"] {
        let runs = match target {
            "wasm" => super::backend_tools::command_available("node"),
            _ => cfg!(unix),
        };
        if !runs {
            continue;
        }
        let (compiled_code, mut compiled, shown) = run(fixture, text, &["--target", target]);
        assert_ne!(compiled, Value::Null, "{shown}");
        assert_eq!(compiled["target"], target);
        compiled["target"] = Value::Null;
        assert_eq!(compiled, interpreted, "{target}");
        assert_eq!(compiled_code, code);
    }
    assert_eq!(code == Some(0), interpreted["passed"] == true);
    interpreted
}

#[test]
fn declared_inputs_answer_every_channel_and_capture_writes_on_every_engine() {
    let fixture = temp_dir::TempDir::new_canonical("declared-inputs-all");
    let report = on_all(&fixture, &source(PASSING));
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
    let report = on_all(&fixture, &test("@given_file(\"in/other.txt\", \"other\")"));
    let row = &report["tests"][0];
    assert_eq!(row["outcome"], "undeclared_read", "{report}");
    let failure = row["failure"].as_str().unwrap();
    assert!(
        failure.contains("undeclared file \"in/a.txt\""),
        "{failure}"
    );
    // The declared text wins over the file at the same path.
    let report = on_all(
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
    semaprax::declared_inputs::compiled_run(&output.stdout, &output.status.to_string())
}

/// A runner fixes the time; without one, a test that reads it is refused.
#[test]
fn declared_inputs_take_a_fixed_time_from_the_runner_on_both_engines() {
    use semaprax::declared_inputs::{
        emit_native, interpret, tests, tests_at, CommandSteps, TestOutcome,
    };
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
        let interpreted =
            interpret(&resolved, &selected[0], CommandSteps::Exactly(10_000)).unwrap();
        assert_eq!(interpreted.outcome, TestOutcome::Returned(result));
        assert_eq!(interpreted.stdout, format!("{time}\n").as_bytes());
        let timeless = interpret(&resolved, &selected[1], CommandSteps::Exactly(10_000)).unwrap();
        assert_eq!(selected[1].failure(&timeless), None);

        for (test, expected) in selected.iter().zip([&interpreted, &timeless]) {
            let c = emit_native(&resolved, test).unwrap();
            assert!(!c.contains("timespec_get") && !c.contains("time.h"));
            assert_eq!(&run_declared(&c), expected);
        }
    }
}

#[path = "given_clock.rs"]
mod given_clock;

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
        let report = on_all(&fixture, &source(&PASSING.replace(from, to)));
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

    // The graph and the documentation show them, before and after `fmt`.
    let graph = |program: &semaprax::ast::Program| semaprax::graph::to_json(program).unwrap();
    assert_eq!(graph(&program), graph(&again));
    let shown: Value = serde_json::from_str(&graph(&program)).unwrap();
    assert_eq!(shown["test_inputs"]["authority"], "none");
    let listed = &shown["test_inputs"]["tests"][0];
    assert_eq!(listed["function"], "app.test_all");
    let rows = listed["attributes"].as_array().unwrap();
    let listed: Vec<_> = rows
        .iter()
        .map(|row| (row["attribute"].as_str().unwrap(), row["values"].clone()))
        .collect();
    let written: Vec<_> = items(&program)
        .iter()
        .map(|(kind, values)| (kind.name(), serde_json::json!(values)))
        .collect();
    assert_eq!(listed, written);
    let plain = semaprax::check(&source(""), "case.spx").unwrap();
    assert!(!graph(&plain).contains("test_inputs"));

    let fixture = temp_dir::TempDir::new_canonical("declared-inputs-doc");
    let document = |text: &str, more: &[&str]| {
        std::fs::write(fixture.join("case.spx"), text).unwrap();
        let output = cli(&fixture, &[&["doc", "case.spx"], more].concat());
        assert!(output.status.success(), "{}", stderr(&output));
        stdout(&output).to_owned()
    };
    let attribute = "@given_env(\"ZED\", \"last\")";
    let page = document(&canonical, &[]);
    assert!(
        page.contains(&format!(
            "\n{attribute}\n@given_env(\"ALPHA\", \"first\")\n"
        )),
        "{page}"
    );
    assert!(page.contains("Test inputs"), "{page}");
    let data: Value = serde_json::from_str(&document(&canonical, &["--json"])).unwrap();
    assert!(
        data.to_string().contains("\"label\":\"Test inputs\""),
        "{data}"
    );
    // Formatting moves the locations and nothing else.
    let data = |text: &str| {
        let mut data: Value = serde_json::from_str(&document(text, &["--json"])).unwrap();
        for entry in data["declarations"].as_array_mut().unwrap() {
            entry["location"] = Value::Null;
        }
        data
    };
    assert_eq!(data(&text), data(&canonical));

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
        ("@id(\"app.r\")\n@given_timestamp(\"a\")\n", "SPX-P102"),
        ("@id(\"app.r\")\n@given_clock(\"a\")\n", "SPX-P131"),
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
    for target in [&[][..], &["--target", "native"], &["--target", "wasm"]] {
        let (code, _, shown) = run(&fixture, &text, target);
        assert_eq!(code, Some(1));
        assert!(shown.contains("SPX-F118"), "{shown}");
        assert!(shown.contains("`file_stat` in `app.size`"), "{shown}");
    }
}

#[test]
fn a_source_command_project_runs_declared_inputs_on_every_engine() {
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
        &["test", "--json", "--target", "wasm"],
        &["test", "--json", "--target", "native"],
    ] {
        if cfg!(windows) && target.contains(&"native")
            || target.contains(&"wasm") && !super::backend_tools::command_available("node")
        {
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
    // Only `test_show` declares inputs, so only it has boundary runs.
    let output = fixture.cli(&["test", "--boundary-answers", "--json"]);
    let shown = format!("{}{}", stdout(&output), stderr(&output));
    assert_eq!(output.status.code(), Some(1), "{shown}");
    let found: Value = serde_json::from_slice(&output.stdout).unwrap();
    let runs = found["runs"].as_array().unwrap().iter();
    let runs: Vec<_> = runs
        .map(|row| {
            assert_eq!(row["stable_id"], "decimal.tests.test_show");
            let text = |name: &str| row[name].as_str().unwrap().to_owned();
            format!("{} {} {}", text("input"), text("answer"), text("ending"))
        })
        .collect();
    assert_eq!(
        runs,
        [
            "file app.spx empty returned",
            "file app.spx largest returned",
            "file app.spx missing refused",
            "file app.spx invalid_utf8 refused",
            "arguments empty failed",
            // This path is another file, which the test does not declare.
            "arguments largest failed",
            "arguments invalid_utf8 refused",
        ]
    );
    let output = fixture.cli(&["test", "--boundary-answers"]);
    assert!(stdout(&output).contains("app.spx:"), "{output:?}");
    let selected = fixture.cli(&["test", "--case", "decimal.tests.test_show", "--json"]);
    assert_eq!(selected.status.code(), Some(1));
    assert!(
        stdout(&selected).contains("SPX-F118"),
        "{}",
        stdout(&selected)
    );
}

/// A Project whose tests declare no input has nothing to replace.
#[test]
fn boundary_answers_need_a_declared_input_in_a_project() {
    let manifest = MANIFEST.replace("[dependencies]\nstd.int.decimal = \"=0.1.0\"\n\n", "");
    let app = r#"module decimal.command;
permit { fs.read, process.args.read, process.stderr.write, process.stdout.write }
@id("decimal.command.main")
fn main() -> i64 uses { fs.read, process.args.read, process.stderr.write, process.stdout.write } { 0 }
"#;
    let tests = r#"module decimal.tests;
@id("decimal.tests.main") fn main() -> i64 { 0 }
@id("decimal.tests.test_plain") fn test_plain() -> i64 { 0 }
"#;
    let fixture = NativeFixture::with_project("boundary-plain", &manifest, app, tests);
    let output = fixture.cli(&["test", "--boundary-answers"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        stderr(&output).contains("no test here declares an input"),
        "{output:?}"
    );
}

/// Wasm needs no attribute to run a test that reads nothing, and says which
/// attribute a test that reads something lacks.
#[test]
fn a_project_without_declared_inputs_runs_its_tests_on_wasm() {
    let manifest = MANIFEST.replace("[dependencies]\nstd.int.decimal = \"=0.1.0\"\n\n", "");
    let app = r#"module decimal.command;
permit { fs.read, process.args.read, process.stderr.write, process.stdout.write }
@id("decimal.command.half") fn half(value: i64) -> i64 requires value > 0 { value / 2 }
@id("decimal.command.count") fn count() -> usize uses { process.args.read } { args_len() }
@id("decimal.command.main")
fn main() -> i64 uses { fs.read, process.args.read, process.stderr.write, process.stdout.write }
{
    if args_len() == 1usize {
        let path = arg_utf8(0usize);
        let text = file_read_text(path);
        let view = string_as_str(text);
        if stdout_write(str_as_bytes(view)) > 0usize { 0 } else { 1 }
    } else {
        let usage = "nothing to show";
        let view = string_as_str(usage);
        let ignored = stderr_write(str_as_bytes(view));
        1
    }
}
"#;
    let tests = |case: &str| {
        format!(
            r#"module decimal.tests;
use function @id("decimal.command.half") from decimal.command as half;
use function @id("decimal.command.count") from decimal.command as count;
permit {{ process.args.read }}
@id("decimal.tests.main") fn main() -> i64 {{ 0 }}
@id("decimal.tests.test_good") fn test_good() -> i64 {{ if half(8) == 4 {{ 0 }} else {{ 1 }} }}
{case}"#
        )
    };
    let run = |case: &str| {
        let fixture = NativeFixture::with_project("plain-wasm", &manifest, app, &tests(case));
        let output = fixture.cli(&["test", "--target", "wasm", "--json"]);
        let shown = format!("{}{}", stdout(&output), stderr(&output));
        fixture.scratch_empty();
        (output.status.code(), shown)
    };
    let (code, shown) = run(
        "@id(\"decimal.tests.test_args\") fn test_args() -> i64 uses { process.args.read } { if count() == 0usize { 0 } else { 1 } }",
    );
    assert_eq!(code, Some(1), "{shown}");
    assert!(shown.contains("SPX-P131"), "{shown}");
    assert!(shown.contains("declares no `@given_args`"), "{shown}");
    if !super::backend_tools::command_available("node") {
        return;
    }
    let (code, shown) = run("");
    assert_eq!(code, Some(0), "{shown}");
    let report: Value = serde_json::from_str(&shown).unwrap();
    assert_eq!(report["target"], "wasm");
    assert_eq!(report["tests"].as_array().unwrap().len(), 2, "{report}");
    let (code, shown) = run("@id(\"decimal.tests.test_bad\") fn test_bad() -> i64 { half(0) }");
    assert_eq!(code, Some(1), "{shown}");
    let report: Value = serde_json::from_str(&shown).unwrap();
    assert_eq!(
        report["tests"][2]["failure"],
        "failed with `semaprax.contract.v1` status 1"
    );
}

/// These profiles read larger texts and one file the caller selects, which no
/// declared answer covers.
#[test]
fn declared_inputs_refuse_the_larger_source_command_profiles() {
    let app = r#"module decimal.command;
permit { fs.read, process.args.read, process.stderr.write, process.stdout.write }
@id("decimal.command.main")
fn main() -> i64 uses { fs.read, process.args.read, process.stderr.write, process.stdout.write }
{
    if args_len() == 1usize {
        let path = arg_utf8(0usize);
        let text = file_read_text(path);
        let view = string_as_str(text);
        if stdout_append(str_as_bytes(view)) > 0usize { 0 } else { 1 }
    } else {
        let usage = "nothing to show";
        let view = string_as_str(usage);
        let ignored = stderr_append(str_as_bytes(view));
        1
    }
}
"#;
    let plain = r#"module decimal.tests;
permit { process.args.read }
@id("decimal.tests.main") fn main() -> i64 { 0 }
@id("decimal.tests.test_args")
fn test_args() -> i64 uses { process.args.read } { if args_len() == 0usize { 0 } else { 1 } }
"#;
    let declared = plain.replace("test_args\")\n", "test_args\")\n@given_args()\n");
    assert_ne!(declared, plain);
    let manifest = |profile, input| {
        MANIFEST
            .replace("source-command.v1", profile)
            .replace("argv-utf8+file-text.v1", input)
            .replace("[dependencies]\nstd.int.decimal = \"=0.1.0\"\n\n", "")
    };
    let output = "source-command.resource-output.v1";
    let selected = "source-command.selected-file.v1";
    let both = "source-command.selected-file.resource-output.v1";
    let listed = "argv-utf8+file-text.v1";
    let chosen = "argv-utf8+selected-file.follow.v1";
    let chosen_of_256 = "argv-utf8-256+selected-file.follow.v1";
    let wasm = &["--target", "wasm"][..];
    let every = &[wasm, &["--target", "native"], &[]][..];
    for (profile, input, tests, targets) in [
        (output, listed, plain, &[wasm][..]),
        (output, listed, &declared, every),
        (selected, chosen, &declared, every),
        (both, chosen_of_256, &declared, every),
    ] {
        let manifest = manifest(profile, input);
        // Only the resource-output profiles append.
        let app = if profile == selected {
            app.replace("_append", "_write")
        } else {
            app.to_owned()
        };
        let fixture = NativeFixture::with_project("larger-profile", &manifest, &app, tests);
        for target in targets {
            let output = fixture.cli(&[&["test", "--json"], *target].concat());
            let shown = format!("{}{}", stdout(&output), stderr(&output));
            assert_eq!(output.status.code(), Some(1), "{shown}");
            if !cfg!(all(unix, target_pointer_width = "64"))
                && (profile == selected || profile == both)
            {
                // Project admission checks the selected-file host before test selection.
                let diagnostic: serde_json::Value = serde_json::from_str(&shown).unwrap();
                assert_eq!(diagnostic["code"], "SPX-B104");
                assert_eq!(
                    diagnostic["message"],
                    format!("{profile} requires a native64 Unix host")
                );
            } else {
                assert!(shown.contains("SPX-F118"), "{shown}");
                assert!(shown.contains("larger texts and selected files"), "{shown}");
            }
            fixture.scratch_empty();
        }
    }
}

/// Inputs at the edges of every limit, on tests that mostly fail: `outcome` is
/// what each one must report.
const EDGES: &[(&str, &str, &str, &str)] = &[
    (
        "bad_utf8",
        "@given_file(\"w\", \"\")",
        "    let n = write(0usize, 1usize);\n    let name = \"w\";\n    let text = file_read_text(string_as_str(name));\n    if string_len(text) == 0 { 0usize } else { 1usize }",
        "`semaprax.text.v1` status 3",
    ),
    ("short_data", "", "    write(1usize, 41usize)", "`semaprax.filesystem.v1` status 4"),
    (
        "twice",
        "",
        "    write(1usize, 1usize) + write(1usize, 1usize)",
        "`semaprax.filesystem.v1` status 3",
    ),
    ("division", "", "    let n = args_len();\n    1usize / n", "`semaprax.arithmetic.v1` status 4"),
    ("contract", "", "    need(args_len())", "`semaprax.contract.v1` status 1"),
    ("maximum", "@given_file(\"a\", \"xy\")", "    read(\"a\", 1usize)", "`semaprax.filesystem.v1` status 4"),
    ("huge", "@given_file(\"a\", \"xy\")", "    read(\"a\", 65537usize)", "`semaprax.filesystem.v1` status 4"),
    ("path", "", "    read(\"../a\", 1usize)", "`semaprax.filesystem.v1` status 1"),
    ("text_path", "", "    let name = \"a/./b\";\n    let text = file_read_text(string_as_str(name));\n    if string_len(text) == 0 { 0usize } else { 1usize }", "`semaprax.filesystem.v1` status 1"),
    ("undeclared", "", "    read(\"é\\\"x\", 9usize)", "read the undeclared file \"é\\\"x\""),
    ("environment", "", "    let value = env_value_utf8(1usize);\n    if str_len_bytes(value) == 0 { 0usize } else { 1usize }", "`semaprax.environment-input.v1` status 1"),
    ("argument", "", "    let value = arg_utf8(7usize);\n    if str_len_bytes(value) == 0 { 0usize } else { 1usize }", "`semaprax.command-input.v1` status 1"),
    ("depth", "", "    deep(300usize)", "exceeded the call-depth bound"),
    ("empty_stdin", "", "    let input = stdin_read();\n    byte_len(bytes_as_slice(input))", ""),
    ("empty_file", "@given_file(\"a\", \"\")", "    read(\"a\", 0usize)", ""),
    (
        "replaced",
        "@given_file(\"w\", \"old\")\n@expect_file(\"w\", \"q/w\")",
        "    let name = \"w\";\n    let path = str_as_bytes(string_as_str(name));\n    let first = \"longer first text\";\n    let one = str_as_bytes(string_as_str(first));\n    let a = file_write_atomic(path, 1usize, one, byte_len(one));\n    let second = \"q/w\";\n    let two = str_as_bytes(string_as_str(second));\n    let b = file_write_atomic(path, 1usize, two, byte_len(two));\n    let text = file_read_text(string_as_str(name));\n    let expected = \"q/w\";\n    if text == expected { 0usize } else { 1usize }",
        "",
    ),
];

const EDGE_FUNCTIONS: &str = r#"module app.edge;

permit { PERMITS }

@id("app.main") fn main() -> i64 { 0 }

@id("app.write")
fn write(first: usize, size: usize) -> usize
    uses { fs.write }
{
    let name = "w";
    let bytes = [255u8, 255u8, 255u8, 255u8];
    let data = array_as_slice(bytes);
    let path = str_as_bytes(string_as_str(name));
    if first == 0usize {
        file_write_atomic(path, 1usize, data, size)
    } else {
        file_write_new(path, 1usize, data, size)
    }
}

@id("app.read")
fn read(name: string, size: usize) -> usize
    uses { fs.read }
{
    let path = str_as_bytes(string_as_str(name));
    let data = file_read(path, byte_len(path), size);
    byte_len(bytes_as_slice(data))
}

@id("app.need")
fn need(count: usize) -> usize
    requires count > 5usize
{
    count
}

@id("app.deep")
fn deep(count: usize) -> usize
{
    if count == 0usize { 0usize } else { 1usize + deep(count - 1usize) }
}

"#;

#[test]
fn declared_inputs_give_equal_results_at_the_edges_on_every_engine() {
    let mut text = EDGE_FUNCTIONS.replace("PERMITS", PERMITS);
    let mut add = |name: &str, attributes: &str, body: &str| {
        text.push_str(&format!(
            "@id(\"app.{name}_value\")\nfn {name}_value() -> usize\n    uses {{ {PERMITS} }}\n{{\n{body}\n}}\n\n@id(\"app.test_{name}\")\n@given_env(\"A\", \"\")\n@given_stdin(\"\")\n@given_args()\n{attributes}\nfn test_{name}() -> i64\n    uses {{ {PERMITS} }}\n{{\n    if {name}_value() == 0usize {{ 0 }} else {{ 1 }}\n}}\n\n"
        ));
    };
    for (name, attributes, body, _) in EDGES {
        add(name, attributes, body);
    }
    // Text reads consume operations but reserve no bytes.
    let mut reads = "    let name = \"a\";\n".to_owned();
    for index in 0..17 {
        reads.push_str(&format!(
            "    let b{index} = file_read_text(string_as_str(name));\n"
        ));
    }
    add(
        "text_reads",
        "@given_file(\"a\", \"\")",
        &(reads + "    0usize"),
    );
    // The seventeenth full byte-read request exceeds the 1 MiB reservation.
    let reads = (0..17)
        .map(|index| format!("    let b{index} = read(\"a\", 65536usize);\n"))
        .collect::<String>();
    add(
        "budget",
        "@given_file(\"a\", \"\")",
        &(reads + "    0usize"),
    );
    let fixture = temp_dir::TempDir::new_canonical("declared-inputs-edges");
    let report = on_all(&fixture, &text);
    let rows = report["tests"].as_array().unwrap();
    assert_eq!(rows.len(), EDGES.len() + 2);
    let text_reads = ("text_reads", "", "", "");
    let budget = ("budget", "", "", "`semaprax.filesystem.v1` status 4");
    for (row, (name, _, _, expected)) in rows.iter().zip(EDGES.iter().chain([&text_reads, &budget]))
    {
        assert_eq!(row["name"], format!("test_{name}"));
        match row["failure"].as_str() {
            None => assert_eq!(*expected, "", "{row}"),
            Some(failure) => {
                assert!(!expected.is_empty(), "{row}");
                assert!(failure.contains(expected), "{row}");
            }
        }
    }
}

/// The names a module imports, all functions of `env`.
fn imports(module: &[u8]) -> Vec<String> {
    let mut names = Vec::new();
    for payload in Parser::new(0).parse_all(module) {
        if let Payload::ImportSection(section) = payload.unwrap() {
            for import in section.into_imports() {
                let import = import.unwrap();
                assert_eq!(import.module, "env");
                assert!(matches!(import.ty, wasmparser::TypeRef::Func(_)));
                names.push(import.name.to_owned());
            }
        }
    }
    names
}

#[test]
fn declared_inputs_wasm_module_imports_no_file_environment_argument_or_stdin_function() {
    let text = source(PASSING);
    let program = semaprax::check(&text, "case.spx").unwrap();
    let tests = semaprax::declared_inputs::tests(&program, false).unwrap();
    let resolved = semaprax::hir::resolve(&program).unwrap();
    let module = semaprax::declared_inputs::emit_wasm(&resolved, &tests[0]).unwrap();
    let names = imports(&module);
    assert!(names.len() > 10, "{names:?}");
    for name in &names {
        // Arithmetic, byte buffers and texts: functions of their arguments.
        assert!(
            [
                "spx_add",
                "spx_sub",
                "spx_mul",
                "spx_div",
                "spx_rem",
                "spx_neg",
                "spx_contract_fail"
            ]
            .contains(&name.as_str())
                || name.starts_with("spx_bytes_")
                || name.starts_with("spx_string_"),
            "{names:?}"
        );
    }
    assert!(module.windows(6).any(|bytes| bytes == b"typed "));
}

#[test]
fn declared_inputs_wasm_refuses_what_it_cannot_lower() {
    let fixture = temp_dir::TempDir::new_canonical("declared-inputs-wasm-refused");
    // The test reads no clock, but its module holds a `main` that does.
    let text = r#"module app.main;

permit { clock.read }

@id("app.main")
fn main() -> i64
    uses { clock.read }
{
    if clock_read() > 0 { 0 } else { 1 }
}

@id("app.test_pure")
fn test_pure() -> i64
{
    0
}
"#;
    let interpreter: &[&str] = &[];
    let native: &[&str] = &["--target", "native"];
    let wasm: &[&str] = &["--target", "wasm"];
    for more in [interpreter, native, wasm] {
        if more == native && !cfg!(unix) {
            continue;
        }
        let (code, _, shown) = run(&fixture, text, more);
        if more == wasm {
            assert_eq!(code, Some(1), "{shown}");
            assert!(shown.contains("SPX-F118"), "{shown}");
            assert!(shown.contains("`clock_read`"), "{shown}");
        } else {
            assert_eq!(code, Some(0), "{shown}");
        }
    }
}

const ANSWERS: &str = r#"@id("app.test_answers")
@given_stdin("typed ", "", "long")
@given_args("--flag", "é")
@given_args("--other", "é")
@given_env("ALPHA", "first", "1")
@given_env("ZED", "last")
fn test_answers() -> i64
    uses { process.args.read, process.environment.read, process.stderr.write, process.stdin.read, process.stdout.write }
{
    if report() { 0 } else { 1 }
}
"#;

#[test]
fn declared_answers_run_every_combination_on_every_engine() {
    let fixture = temp_dir::TempDir::new_canonical("declared-answers");
    let report = on_all(&fixture, &source(ANSWERS));
    assert_eq!(report["passed"], true, "{report}");
    let rows = report["tests"].as_array().unwrap();
    assert_eq!(rows.len(), 12, "{report}");
    let given = |row: &Value| row["given"].clone();
    // An input with one answer is not named, and the last one changes first.
    assert_eq!(
        given(&rows[0]),
        serde_json::json!([
            "@given_stdin(\"typed \")",
            "@given_args(\"--flag\", \"é\")",
            "@given_env(\"ALPHA\", \"first\")"
        ])
    );
    assert_eq!(given(&rows[1])[2], "@given_env(\"ALPHA\", \"1\")");
    assert_eq!(given(&rows[11])[0], "@given_stdin(\"long\")");
    assert_eq!(rows[11]["stdout"], "longé");
    assert!(report.get("incomplete").is_none(), "{report}");

    // One combination fails, and the text report names it.
    let failing = ANSWERS.replace("fn test_answers", "@expect_stdout(\"é\")\nfn test_answers");
    let (_, report, _) = run(&fixture, &source(&failing), &[]);
    let failed = report["tests"].as_array().unwrap().iter();
    assert_eq!(failed.filter(|row| row["passed"] == false).count(), 8);
    let output = cli(&fixture, &["test", "case.spx"]);
    assert_eq!(output.status.code(), Some(1));
    let shown = stderr(&output);
    assert!(
        shown.contains("failed app.test_answers: stdout is \"longé\", expected \"é\"\n  given: @given_stdin(\"long\") @given_args(\"--flag\", \"é\") @given_env(\"ALPHA\", \"first\")\n"),
        "{shown}"
    );
    assert!(shown.contains("tests failed: 8 of 12"), "{shown}");

    // `fmt` keeps the answers.
    let program = semaprax::check(&source(ANSWERS), "case.spx").unwrap();
    let canonical = semaprax::format::canonical(&program);
    assert!(
        canonical.contains("@given_stdin(\"typed \", \"\", \"long\")\n"),
        "{canonical}"
    );
    let again = semaprax::check(&canonical, "case.spx").unwrap();
    assert_eq!(semaprax::format::canonical(&again), canonical);
    assert_eq!(
        semaprax::graph::to_json(&program).unwrap(),
        semaprax::graph::to_json(&again).unwrap()
    );
}

#[test]
fn declared_answers_over_the_bound_are_incomplete_and_fail() {
    let fixture = temp_dir::TempDir::new_canonical("declared-answers-bound");
    let texts = |count: usize| {
        let texts: Vec<String> = (0..count).map(|index| format!("\"{index}\"")).collect();
        texts.join(", ")
    };
    let test = |count: usize| {
        source(&format!(
            "@id(\"app.test_many\")\n@given_stdin({})\nfn test_many() -> i64\n    uses {{ process.stdin.read }}\n{{\n    let input = stdin_read();\n    if byte_len(bytes_as_slice(input)) > 0usize {{ 0 }} else {{ 1 }}\n}}\n",
            texts(count)
        ))
    };
    let (code, report, shown) = run(&fixture, &test(64), &[]);
    assert_eq!(code, Some(0), "{shown}");
    assert_eq!(report["tests"].as_array().unwrap().len(), 64);
    let (code, report, shown) = run(&fixture, &test(65), &[]);
    assert_eq!(code, Some(1), "{shown}");
    assert_eq!(report["passed"], false);
    assert_eq!(report["tests"].as_array().unwrap().len(), 64);
    assert_eq!(
        report["incomplete"],
        serde_json::json!([{"stable_id": "app.test_many", "ran": 64, "combinations": 65}])
    );
    let output = cli(&fixture, &["test", "case.spx"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("incomplete app.test_many: ran 64 of 65 combinations"),
        "{}",
        stderr(&output)
    );
    // No run failed, so none is counted as failed.
    assert!(!stderr(&output).contains("tests failed"), "{output:?}");
    let output = cli(&fixture, &["test", "case.spx", "--summary"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout(&output), "suite 64 passed 0 failed 1 skipped\n");
}

/// `copy` reads `in/a.txt`, writes `out/b.txt` and reads both again.
fn calls(attributes: &str) -> String {
    source(&format!(
        "@id(\"app.test_calls\")\n@given_file(\"in/a.txt\", \"hello\")\n@given_args()\n{attributes}\nfn test_calls() -> i64\n    uses {{ fs.read, fs.write, process.args.read, process.stdout.write }}\n{{\n    println(\"copied\");\n    if args_len() == 0usize && copy() {{ 0 }} else {{ 1 }}\n}}\n"
    ))
}

#[test]
fn declared_call_expectations_check_the_ordered_calls() {
    let fixture = temp_dir::TempDir::new_canonical("declared-calls");
    let keeps = calls(
        "@expect_called(\"args_len\")\n@expect_not_called(\"file_write_atomic\")\n@expect_not_called(\"file_read out/b.txt\")\n@expect_followed_by(\"stdout_write\", \"file_read in/a.txt\")\n@expect_followed_by(\"file_write_new out/b.txt\", \"file_read_text out/b.txt\")\n@expect_call_count(\"file_read_text\", \"2\")\n@expect_call_count(\"file_read in/a.txt\", \"1\")\n@expect_call_count(\"arg_utf8\", \"0\")",
    );
    let (code, report, shown) = run(&fixture, &keeps, &[]);
    assert_eq!(code, Some(0), "{shown}");
    assert_eq!(
        report["tests"][0]["calls"],
        serde_json::json!([
            "stdout_write",
            "args_len",
            "file_read in/a.txt",
            "file_write_new out/b.txt",
            "file_read_text out/b.txt",
            "file_read_text in/a.txt"
        ])
    );
    let program = semaprax::check(&keeps, "case.spx").unwrap();
    let canonical = semaprax::format::canonical(&program);
    let again = semaprax::check(&canonical, "case.spx").unwrap();
    assert_eq!(
        semaprax::graph::to_json(&program).unwrap(),
        semaprax::graph::to_json(&again).unwrap()
    );
    for (attribute, message) in [
        (
            "@expect_called(\"arg_utf8\")",
            "`arg_utf8` was not called; the calls were stdout_write, args_len, file_read in/a.txt",
        ),
        (
            "@expect_not_called(\"file_write_new\")",
            "`file_write_new` was called, as call 4",
        ),
        (
            "@expect_followed_by(\"file_read_text\", \"file_write_new\")",
            "`file_read_text` was not followed by `file_write_new`",
        ),
        (
            "@expect_followed_by(\"arg_utf8\", \"args_len\")",
            "`arg_utf8` was not called",
        ),
        (
            "@expect_call_count(\"file_read_text\", \"1\")",
            "`file_read_text` was called 2 times, expected 1",
        ),
    ] {
        let (code, report, shown) = run(&fixture, &calls(attribute), &[]);
        assert_eq!(code, Some(1), "{shown}");
        let failure = report["tests"][0]["failure"].as_str().unwrap();
        assert!(failure.starts_with(message), "{failure}");
    }
    // A test that made more calls than are kept is not judged on the first ones.
    let many = "module app.main;\n\npermit { process.args.read }\n\n@id(\"app.main\")\nfn main() -> i64\n{\n    0\n}\n\n@id(\"app.test_many\")\n@given_args()\n@expect_not_called(\"arg_utf8\")\nfn test_many() -> i64\n    uses { process.args.read }\n{\n    let mut count = 0usize;\n    while count < 4096usize {\n        count = count + 1usize + args_len();\n    }\n    0\n}\n";
    let (code, _, shown) = run(&fixture, many, &[]);
    assert_eq!(code, Some(0), "{shown}");
    let (code, report, shown) = run(&fixture, &many.replace("4096usize", "4097usize"), &[]);
    assert_eq!(code, Some(1), "{shown}");
    let failure = report["tests"][0]["failure"].as_str().unwrap();
    assert!(
        failure.contains("more host calls than are kept"),
        "{failure}"
    );
    // The compiled tests list no calls, so they refuse instead of passing.
    for target in ["native", "wasm"] {
        let (code, _, shown) = run(&fixture, &keeps, &["--target", target]);
        assert_eq!(code, Some(1), "{shown}");
        assert!(shown.contains("SPX-F118"), "{shown}");
        assert!(shown.contains("expects host calls"), "{shown}");
    }
}

#[test]
fn declared_read_answers_require_fallback_only_for_empty_stdin() {
    let fixture = temp_dir::TempDir::new_canonical("declared-read-answers");
    let text = source(
        r#"@id("app.test_fallback")
@given_stdin("", "é")
@expect_followed_by("stdin_read=empty", "stdout_write")
fn test_fallback() -> i64
    uses { process.stdin.read, process.stdout.write }
{
    let input = stdin_read();
    if byte_len(bytes_as_slice(input)) == 0usize {
        println("fallback");
        0
    } else { 0 }
}
"#,
    );
    let (code, report, shown) = run(&fixture, &text, &[]);
    assert_eq!(code, Some(0), "{shown}");
    let rows = report["tests"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0]["calls"],
        serde_json::json!(["stdin_read=empty", "stdout_write"])
    );
    assert_eq!(rows[1]["calls"], serde_json::json!(["stdin_read=nonempty"]));
    assert_eq!(rows[1]["stdout"], "");

    // Both arms still return zero, but only the empty one misses its fallback.
    let wrong = text.replace("== 0usize", "> 0usize");
    let (code, report, shown) = run(&fixture, &wrong, &[]);
    assert_eq!(code, Some(1), "{shown}");
    assert_eq!(report["tests"][0]["passed"], false, "{shown}");
    assert_eq!(report["tests"][1]["passed"], true, "{shown}");
    assert!(
        report["tests"][0]["failure"]
            .as_str()
            .unwrap()
            .contains("stdout_write"),
        "{shown}"
    );

    let (header, _) = text.rsplit_once("    let input = stdin_read();").unwrap();
    let missing = format!("{header}    0\n}}\n");
    let (code, report, shown) = run(&fixture, &missing, &[]);
    assert_eq!(code, Some(1), "{shown}");
    for row in report["tests"].as_array().unwrap() {
        assert!(
            row["failure"].as_str().unwrap().contains("not called"),
            "{shown}"
        );
    }

    for target in ["native", "wasm"] {
        let (code, _, shown) = run(&fixture, &text, &["--target", target]);
        assert_eq!(code, Some(1), "{shown}");
        assert!(shown.contains("SPX-F118"), "{shown}");
    }
    for bad in ["stdin_read=unknown", "stdin_read=", "stdout_write=empty"] {
        let invalid = text.replace("stdin_read=empty", bad);
        let error = semaprax::parse(&invalid, "case.spx").unwrap_err();
        assert_eq!(error.code, "SPX-P131", "{bad}: {error:?}");
    }
}

#[test]
fn declared_read_answers_track_each_file_read_across_an_atomic_write() {
    let fixture = temp_dir::TempDir::new_canonical("declared-file-answers");
    let text = source(
        r#"@id("app.test_replaced")
@given_file("w", "")
@expect_followed_by("file_read_text=empty w", "file_write_atomic w")
@expect_followed_by("file_read=nonempty w", "stdout_write")
@expect_call_count("file_read=nonempty w", "1")
@expect_call_count("file_read w", "2")
@expect_call_count("file_read_text", "2")
@expect_called("file_read_text w")
fn test_replaced() -> i64
    uses { fs.read, fs.write, process.stdout.write }
{
    let name = "w";
    let path = str_as_bytes(string_as_str(name));
    let before = file_read_text(string_as_str(name));
    let first = file_read(path, 1usize, 8usize);
    let value = "é";
    let bytes = str_as_bytes(string_as_str(value));
    let written = file_write_atomic(path, 1usize, bytes, byte_len(bytes));
    let after = file_read_text(string_as_str(name));
    let last = file_read(path, 1usize, 8usize);
    println("done");
    if string_len(before) == 0 && byte_len(bytes_as_slice(first)) == 0usize && written == 2usize && after == value && byte_len(bytes_as_slice(last)) == 2usize { 0 } else { 1 }
}
"#,
    );
    let program = semaprax::check(&text, "case.spx").unwrap();
    let canonical = semaprax::format::canonical(&program);
    assert!(canonical
        .contains(r#"@expect_followed_by("file_read_text=empty w", "file_write_atomic w")"#));
    let again = semaprax::check(&canonical, "case.spx").unwrap();
    assert_eq!(semaprax::format::canonical(&again), canonical);
    let graph = semaprax::graph::to_json(&program).unwrap();
    assert_eq!(graph, semaprax::graph::to_json(&again).unwrap());
    let json: Value = serde_json::from_str(&graph).unwrap();
    assert_eq!(json["test_inputs"]["authority"], "none");
    assert_eq!(
        json["test_inputs"]["tests"][0]["attributes"][1]["values"],
        serde_json::json!(["file_read_text=empty w", "file_write_atomic w"])
    );
    let (code, report, shown) = run(&fixture, &canonical, &[]);
    assert_eq!(code, Some(0), "{shown}");
    assert_eq!(
        report["tests"][0]["calls"],
        serde_json::json!([
            "file_read_text=empty w",
            "file_read=empty w",
            "file_write_atomic w",
            "file_read_text=nonempty w",
            "file_read=nonempty w",
            "stdout_write"
        ])
    );
    assert!(!fixture.join("w").exists());

    // A nonmatching answer can skip the follow-up. A missing path cannot.
    for (first, reason) in [
        ("file_read_text=empty other", "not called"),
        ("file_read_text=nonempty w", "not followed"),
    ] {
        let wrong = text.replace("file_read_text=empty w", first);
        let (code, report, shown) = run(&fixture, &wrong, &[]);
        assert_eq!(code, Some(1), "{shown}");
        assert!(
            report["tests"][0]["failure"]
                .as_str()
                .unwrap()
                .contains(reason),
            "{shown}"
        );
    }
}

#[test]
fn declared_answers_and_calls_are_checked_when_parsed() {
    for (attribute, message) in [
        ("@given_file(\"b\", \"x\", \"x\")", "gives one answer twice"),
        ("@given_args()", "gives one answer twice"),
        ("@given_file(\"b\")", "write this attribute as"),
        (
            "@expect_called(\"file_open\")",
            "`file_open` is not a host call",
        ),
        (
            "@expect_called(\"stdout_append\")",
            "`stdout_append` is not a host call",
        ),
        (
            "@expect_called(\"args_len x\")",
            "only a file operation takes a path",
        ),
        (
            "@expect_called(\"file_read ../x\")",
            "is not a relative path",
        ),
        (
            "@expect_called(\"stdin_read\")",
            "`stdin_read` needs `process.stdin.read`",
        ),
        (
            "@expect_call_count(\"args_len\", \"01\")",
            "`01` is not a count",
        ),
    ] {
        let error = semaprax::parse(&calls(attribute), "case.spx").unwrap_err();
        assert_eq!(error.code, "SPX-P131", "{error:?}");
        assert!(error.message.contains(message), "{attribute}: {error:?}");
    }
}

/// A scalar Project resolves a law's calls into another module.
#[test]
fn a_project_samples_its_laws() {
    let manifest = "schema = \"semaprax.project.v1\"\nname = \"laws\"\nentry = \"laws.app\"\nsources = [\"app.spx\", \"core.spx\", \"tests.spx\"]\nweb_exports = [\"laws.core.add\"]\ntests = [\"laws.tests\"]\n";
    let app = "module laws.app;\nuse function @id(\"laws.core.add\") from laws.core as add;\n@id(\"laws.app.main\") fn main() -> i64 { add(0, 0) }\n";
    let core = "module laws.core;\n\n@id(\"laws.core.add\")\nfn add(a: i64, b: i64) -> i64\n{\n    a + b\n}\n";
    let tests = |proposition: &str| {
        format!("module laws.tests;\nuse function @id(\"laws.core.add\") from laws.core as add;\n@id(\"laws.tests.law\") law stated(a: i64, b: i64) requires 0 <= a && a <= 9 && 0 <= b && b <= 9 {{ {proposition} }}\n@id(\"laws.tests.main\") fn main() -> i64 {{ 0 }}\n")
    };
    for (proposition, code, message) in [
        (
            "add(a, b) == add(b, a)",
            0,
            "law laws.tests.law proved (body_paths): it holds wherever it returns a value; held on 64 samples and 12 inputs at its constants\n",
        ),
        (
            "add(a, b) == a",
            1,
            "failed laws.tests.law: `add(a, b) == a` is false for a = ",
        ),
    ] {
        let fixture = NativeFixture::with_project("laws", manifest, app, &tests(proposition));
        std::fs::write(fixture.root.join("core.spx"), core).unwrap();
        let plain = fixture.cli(&["test", "semaprax.toml"]);
        let shown = format!(
            "{}{}",
            String::from_utf8_lossy(&plain.stdout),
            String::from_utf8_lossy(&plain.stderr)
        );
        assert_eq!(plain.status.code(), Some(code), "{shown}");
        assert!(shown.contains("project tests passed\n"), "{shown}");
        assert!(shown.contains(message), "{shown}");
        // The envelope stays closed; the law is on stderr.
        let json = fixture.cli(&["test", "semaprax.toml", "--json"]);
        assert_eq!(json.status.code(), Some(code));
        let report: Value = serde_json::from_slice(&json.stdout).unwrap();
        assert!(report.get("laws").is_none());
        assert!(String::from_utf8_lossy(&json.stderr).contains(message));
        let native = fixture.cli(&["test", "semaprax.toml", "--target", "native"]);
        assert!(String::from_utf8_lossy(&native.stderr)
            .contains("note: the laws of this Project are sampled only without --target\n"));
    }
}

/// The measure of a function in another source than the law is compared.
#[test]
fn a_project_law_fails_on_a_measure_of_another_source() {
    let manifest = "schema = \"semaprax.project.v1\"\nname = \"laws\"\nentry = \"laws.app\"\nsources = [\"app.spx\", \"core.spx\", \"tests.spx\"]\nweb_exports = [\"laws.core.spin\"]\ntests = [\"laws.tests\"]\n";
    let app = "module laws.app;\nuse function @id(\"laws.core.spin\") from laws.core as spin;\n@id(\"laws.app.main\") fn main() -> i64 { spin(0) }\n";
    let core = "module laws.core;\n\n@id(\"laws.core.spin\")\nfn spin(n: i64) -> i64\n    requires 0 <= n && n <= 9\n    decreases n\n{\n    if n == 0 { 0 } else { spin(n + 0 * n + 1 - 1) }\n}\n";
    let tests = "module laws.tests;\nuse function @id(\"laws.core.spin\") from laws.core as spin;\n@id(\"laws.tests.law\") law stops(a: i64) requires 1 <= a && a <= 9 { spin(a) == 0 }\n@id(\"laws.tests.main\") fn main() -> i64 { 0 }\n";
    let fixture = NativeFixture::with_project("laws", manifest, app, tests);
    std::fs::write(fixture.root.join("core.spx"), core).unwrap();
    let output = fixture.cli(&["test", "semaprax.toml"]);
    let shown = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{shown}");
    assert!(
        shown.contains("measure below `spin(a) == 0` did not decrease"),
        "{shown}"
    );
}

/// `env_get_or` reads one variable by its name, or takes the fallback.
#[test]
fn a_test_reads_one_environment_variable_by_name() {
    let fixture = temp_dir::TempDir::new_canonical("declared-env-name");
    let text = r#"module app.main;

permit { process.environment.read }

@id("app.main")
fn main() -> i64
{
    0
}

@id("app.test_name")
@given_env("USER_NAME", "Ada")
@given_env("EMPTY", "")
@given_env("ZED", "é")
fn test_name() -> i64
    uses { process.environment.read }
{
    let key = "ZED";
    let fallback = "none";
    let name = env_get_or("USER_NAME", "stranger");
    let last = env_get_or(key, fallback);
    let missing = "<" + env_get_or("USER", fallback) + ">";
    let empty = env_get_or(string_as_str(fallback), "x") + env_get_or("EMPTY", fallback);
    if name == "Ada" && last == "é" && missing == "<none>" && empty == "x" && key == "ZED" { 0 } else { 1 }
}
"#;
    let report = on_all(&fixture, text);
    assert_eq!(report["tests"][0]["passed"], true, "{report}");
}
