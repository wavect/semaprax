//! Bounded CLI execution of the manifest-declared SourceCommand test closure.
use super::*;
use std::path::PathBuf;
use std::process::Output;

pub(super) const MANIFEST: &str = r#"schema = "semaprax.manifest.v1"

[package]
name = "decimal-command"
version = "0.1.0"
profile = "source-command.v1"

[modules]
entry = "decimal.command"
sources = ["app.spx", "tests.spx"]
tests = ["decimal.tests"]

[exports]
web = []

[command]
function = "decimal.command.main"
input = "argv-utf8+file-text.v1"

[capabilities]
required = ["fs.read", "process.args.read", "process.stderr.write", "process.stdout.write"]

[dependencies]
std.int.decimal = "=0.1.0"

[targets]
matrix = ["native64"]
"#;

const APP: &str = r#"module decimal.command;
use function @id("std.int.decimal.canonicalize") from std.int.decimal as canonicalize;
use function @id("std.int.decimal.add") from std.int.decimal as add;
use function @id("std.int.decimal.divide") from std.int.decimal as divide;
permit { fs.read, process.args.read, process.stderr.write, process.stdout.write }

@id("decimal.command.main")
fn main() -> i64 uses { fs.read, process.args.read, process.stderr.write, process.stdout.write }
{
    if args_len() != 1usize {
        let usage = "usage\n";
        let view = string_as_str(usage);
        let ignored = stderr_write(str_as_bytes(view));
        2
    } else {
        let path = arg_utf8(0usize);
        let input = file_read_text(path);
        let value = canonicalize(input);
        let sum = add(value, "1");
        let divisor = "3";
        let output = divide(sum, string_as_str(divisor));
        let view = string_as_str(output);
        let ignored = stdout_write(str_as_bytes(view));
        0
    }
}
"#;

pub(super) struct NativeFixture {
    pub(super) root: temp_dir::TempDir,
    scratch: PathBuf,
}

impl NativeFixture {
    fn new(label: &str, tests: &str) -> Self {
        Self::with_project(label, MANIFEST, APP, tests)
    }

    pub(super) fn with_project(label: &str, manifest: &str, app: &str, tests: &str) -> Self {
        let root = temp_dir::TempDir::new_canonical(&format!("project-native-test-cli-{label}"));
        let scratch = root.join("scratch");
        std::fs::create_dir(&scratch).unwrap();
        std::fs::write(root.join("semaprax.toml"), manifest).unwrap();
        for (name, source) in [("app.spx", app), ("tests.spx", tests)] {
            let path = root.join(name);
            let program = semaprax::parse(source, &path).unwrap();
            std::fs::write(path, semaprax::format::canonical(&program)).unwrap();
        }
        Self { root, scratch }
    }

    pub(super) fn cli(&self, arguments: &[&str]) -> Output {
        if let Some(directory) = std::env::var_os("SEMAPRAX_NATIVE_TEST_DIAGNOSTICS") {
            return diagnostic_capture::run(self, arguments, Path::new(&directory));
        }
        standalone_cli::command(&self.root, arguments)
            .env("TMPDIR", &self.scratch)
            .output()
            .unwrap()
    }

    pub(super) fn scratch_empty(&self) {
        let native = std::fs::read_dir(&self.scratch)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .filter(|name| name.to_string_lossy().starts_with(".semaprax-native-"))
            .collect::<Vec<_>>();
        assert!(native.is_empty(), "native test scratch leaked: {native:?}");
    }
}

fn json(output: &Output) -> serde_json::Value {
    let envelope: serde_json::Value =
        serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
            panic!(
                "invalid JSON: {error}; stdout={} stderr={}",
                stdout(output),
                stderr(output)
            )
        });
    assert_eq!(
        envelope["schema"],
        "semaprax.native-test.v1",
        "expected native case results; stdout={} stderr={}",
        stdout(output),
        stderr(output)
    );
    assert!(
        envelope["cases"].is_array(),
        "native report has no cases array; stdout={} stderr={}",
        stdout(output),
        stderr(output)
    );
    envelope
}

#[test]
#[cfg_attr(windows, ignore = "native SourceCommand adapter is Unix-only")]
fn native_cli_selects_main_and_named_cases_and_reports_untruncated_result() {
    let tests = r#"module decimal.tests;
@id("decimal.tests.main") fn main() -> i64 { 0 }
@id("decimal.tests.test_pass") fn test_pass() -> i64 { 0 }
@id("decimal.tests.test_fail") fn test_fail() -> i64 { 256 }
@id("decimal.tests.test_helper") fn test_helper(value: i64) -> i64 { value }
"#;
    let fixture = NativeFixture::new("cases", tests);
    let default = fixture.cli(&["test", "--json"]);
    assert_eq!(default.status.code(), Some(1));
    assert!(
        stdout(&default).contains("SPX-F102"),
        "{}",
        stdout(&default)
    );
    let output = fixture.cli(&["test", "--target", "native", "--json"]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let envelope = json(&output);
    assert_eq!(envelope["schema"], "semaprax.native-test.v1");
    assert_eq!(envelope["target"], "native");
    assert_eq!(envelope["passed"], false);
    let cases = envelope["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 3);
    assert_eq!(
        cases
            .iter()
            .map(|case| case["stable_id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "decimal.tests.main",
            "decimal.tests.test_fail",
            "decimal.tests.test_pass"
        ]
    );
    assert_eq!(
        cases
            .iter()
            .map(|case| case["passed"].as_bool().unwrap())
            .collect::<Vec<_>>(),
        [true, false, true]
    );
    assert_eq!(cases[1]["result"], 256);
    fixture.scratch_empty();
}

#[test]
#[cfg_attr(windows, ignore = "native SourceCommand adapter is Unix-only")]
fn native_cli_resource_command_rejects_effectful_result_outside_exit_status_range() {
    let manifest = MANIFEST
        .replace("source-command.v1", "source-command.resource-output.v1")
        .replace("[dependencies]\nstd.int.decimal = \"=0.1.0\"\n\n", "");
    let app = r#"module decimal.command;
permit { fs.read, process.args.read, process.stderr.write, process.stdout.write }
@id("decimal.command.main")
fn main() -> i64 uses { fs.read, process.args.read, process.stderr.write, process.stdout.write }
{
    if args_len() != 1usize {
        let message = "usage";
        let view = string_as_str(message);
        let written = stderr_append(str_as_bytes(view));
        2
    } else {
        let path = arg_utf8(0usize);
        let input = file_read_text(path);
        let view = string_as_str(input);
        let written = stdout_append(str_as_bytes(view));
        0
    }
}
"#;
    let tests = r#"module decimal.tests;
permit { process.args.read }
@id("decimal.tests.main") fn main() -> i64 { 0 }
@id("decimal.tests.test_a_range")
fn test_a_range() -> i64 uses { process.args.read } { if args_len() == 0usize { 256 } else { 1 } }
@id("decimal.tests.test_z_after")
fn test_z_after() -> i64 uses { process.args.read } { if args_len() == 0usize { 0 } else { 1 } }
"#;
    let fixture = NativeFixture::with_project("resource-result-range", &manifest, app, tests);
    let default = fixture.cli(&["test", "--json"]);
    assert_eq!(default.status.code(), Some(1));
    assert!(
        stdout(&default).contains("SPX-F102"),
        "{}",
        stdout(&default)
    );
    let output = fixture.cli(&["test", "--target", "native", "--json"]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let envelope = json(&output);
    assert_eq!(envelope["schema"], "semaprax.native-test.v1");
    assert_eq!(envelope["passed"], false);
    let cases = envelope["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 3);
    assert_eq!(cases[0]["role"], "main");
    assert_eq!(cases[0]["passed"], true);
    assert_eq!(cases[1]["stable_id"], "decimal.tests.test_a_range");
    assert_eq!(cases[1]["passed"], false);
    assert_eq!(cases[1]["exit_code"], 1);
    assert_eq!(cases[1]["stdout"], "");
    assert_eq!(
        cases[1]["stderr"],
        "SEMAPRAX source resource command: main returned 256, outside the exit status range 0..=255\n"
    );
    assert_eq!(cases[2]["stable_id"], "decimal.tests.test_z_after");
    assert_eq!(cases[2]["passed"], true);
    assert_eq!(cases[2]["exit_code"], 0);
    fixture.scratch_empty();
    assert_eq!(std::fs::read_dir(&fixture.scratch).unwrap().count(), 0);
}

#[test]
#[cfg_attr(windows, ignore = "native SourceCommand adapter is Unix-only")]
fn native_cli_checked_trap_has_no_result_and_settles_before_next_case() {
    let tests = r#"module decimal.tests;
@id("decimal.tests.main") fn main() -> i64 { 0 }
@id("decimal.tests.divide") fn divide(value: i64) -> i64 { 7 / value }
@id("decimal.tests.test_a_trap") fn test_a_trap() -> i64 {
    let divisor = 0;
    divide(divisor)
}
@id("decimal.tests.test_z_after") fn test_z_after() -> i64 { 0 }
"#;
    let fixture = NativeFixture::new("checked-trap", tests);
    let cwd = std::env::current_dir().unwrap();
    let source_before = ["semaprax.toml", "app.spx", "tests.spx"]
        .map(|name| (name, std::fs::read(fixture.root.join(name)).unwrap()));
    let inventory = || {
        let mut names = std::fs::read_dir(&fixture.root)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect::<Vec<_>>();
        names.sort();
        names
    };
    let inventory_before = inventory();
    let output = fixture.cli(&["test", "--target", "native", "--json"]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let envelope = json(&output);
    assert_eq!(envelope["target"], "native");
    assert_eq!(envelope["passed"], false);
    let cases = envelope["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 3);
    assert_eq!(
        cases
            .iter()
            .map(|case| case["stable_id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "decimal.tests.main",
            "decimal.tests.test_a_trap",
            "decimal.tests.test_z_after"
        ]
    );
    assert_eq!(cases[0]["passed"], true);
    // This is the checked arithmetic runtime status, not a synthetic child
    // failure or a hardware signal. A failed pure root publishes no i64 line.
    let trapped = &cases[1];
    assert_eq!(trapped["passed"], false);
    assert!(trapped["result"].is_null());
    assert_eq!(trapped["exit_code"], 71);
    assert_eq!(trapped["outcome"], "native process exited with code 71");
    assert_eq!(trapped["stdout"], "");
    assert_eq!(
        trapped["stderr"],
        "SEMAPRAX checked arithmetic failure: invalid division\n"
    );
    let following = &cases[2];
    assert_eq!(following["passed"], true);
    assert_eq!(following["result"], 0);
    assert_eq!(following["exit_code"], 0);
    assert_eq!(following["stdout"], "0\n");
    assert_eq!(following["stderr"], "");
    fixture.scratch_empty();
    assert_eq!(std::fs::read_dir(&fixture.scratch).unwrap().count(), 0);
    assert_eq!(std::env::current_dir().unwrap(), cwd);
    assert_eq!(inventory(), inventory_before);
    for (name, bytes) in source_before {
        assert_eq!(std::fs::read(fixture.root.join(name)).unwrap(), bytes);
    }
}

#[test]
#[cfg_attr(windows, ignore = "native SourceCommand adapter is Unix-only")]
fn native_cli_runs_with_zero_arguments_and_project_relative_file_access() {
    let tests = r#"module decimal.tests;
permit { fs.read, process.args.read }
@id("decimal.tests.main")
fn main() -> i64 uses { process.args.read } { if args_len() == 0usize { 0 } else { 1 } }
@id("decimal.tests.test_file")
fn test_file() -> i64 uses { fs.read }
{
    let path = "digits";
    let view = string_as_str(path);
    let contents = file_read_text(view);
    if string_len(contents) == 4 { 0 } else { 1 }
}
"#;
    let fixture = NativeFixture::new("io", tests);
    std::fs::write(fixture.root.join("digits"), "1234").unwrap();
    let output = fixture.cli(&["test", "--target", "native", "--json"]);
    assert!(
        output.status.success(),
        "stdout={} stderr={}",
        stdout(&output),
        stderr(&output)
    );
    let envelope = json(&output);
    assert_eq!(envelope["passed"], true);
    assert_eq!(envelope["cases"].as_array().unwrap().len(), 2);
    assert!(envelope["cases"]
        .as_array()
        .unwrap()
        .iter()
        .all(|case| case["exit_code"] == 0));
    fixture.scratch_empty();
}

#[test]
#[cfg_attr(windows, ignore = "native SourceCommand adapter is Unix-only")]
fn native_cli_times_out_and_reaps_infinite_test() {
    let tests = r#"module decimal.tests;
@id("decimal.tests.main")
fn main() -> i64 { while true { 0 } 0 }
"#;
    let fixture = NativeFixture::new("timeout", tests);
    let output = fixture.cli(&[
        "test",
        "--target",
        "native",
        "--native-timeout-ms",
        "25",
        "--json",
    ]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "stdout={} stderr={}",
        stdout(&output),
        stderr(&output)
    );
    let envelope = json(&output);
    assert_eq!(envelope["passed"], false);
    assert!(envelope["cases"][0]["outcome"]
        .as_str()
        .unwrap()
        .contains("exceeded 25 ms"));
    fixture.scratch_empty();
}

#[test]
#[cfg_attr(windows, ignore = "native SourceCommand adapter is Unix-only")]
fn native_cli_rejects_combined_output_over_limit_and_removes_binary() {
    let tests = r#"module decimal.tests;
permit { process.stdout.write, process.stderr.write }
@id("decimal.tests.main")
fn main() -> i64 uses { process.stdout.write, process.stderr.write }
{
    let out_bytes = [97u8, 98u8, 99u8, 100u8, 101u8, 102u8, 103u8, 104u8];
    let out = stdout_write(array_as_slice(out_bytes));
    let err_bytes = [97u8, 98u8, 99u8, 100u8, 101u8, 102u8, 103u8, 104u8];
    let err = stderr_write(array_as_slice(err_bytes));
    0
}
"#;
    let fixture = NativeFixture::new("output", tests);
    let at_limit = fixture.cli(&[
        "test",
        "--target",
        "native",
        "--native-max-output-bytes",
        "16",
        "--json",
    ]);
    assert!(
        at_limit.status.success(),
        "stdout={} stderr={}",
        stdout(&at_limit),
        stderr(&at_limit)
    );
    let accepted = json(&at_limit);
    assert_eq!(accepted["passed"], true);
    assert_eq!(accepted["cases"][0]["result"], 0);
    assert_eq!(accepted["cases"][0]["stdout"], "abcdefgh");
    assert_eq!(accepted["cases"][0]["stderr"], "abcdefgh");
    fixture.scratch_empty();
    let output = fixture.cli(&[
        "test",
        "--target",
        "native",
        "--native-max-output-bytes",
        "12",
        "--json",
    ]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "stdout={} stderr={}",
        stdout(&output),
        stderr(&output)
    );
    let envelope = json(&output);
    assert!(envelope["cases"][0]["outcome"]
        .as_str()
        .unwrap()
        .contains("exceeded 12 output bytes"));
    fixture.scratch_empty();
}

#[test]
#[cfg_attr(windows, ignore = "native SourceCommand adapter is Unix-only")]
fn native_cli_stops_large_output_before_timeout() {
    // Keep both output effects in the linked closure: stdout alone selects
    // the transcript profile rather than the SourceCommand adapter.
    let tests = r#"module decimal.tests;
permit { process.stderr.write, process.stdout.write }
@id("decimal.tests.main")
fn main() -> i64 uses { process.stderr.write, process.stdout.write }
{
    let text = "abcdefgh";
    let view = string_as_str(text);
    let bytes = str_as_bytes(view);
    let mut index = 0usize;
    while index < 20000usize {
        let written = stdout_append(bytes);
        index = index + 1usize;
        index < 20000usize
    }
    0
}
"#;
    let fixture = NativeFixture::new("large-output", tests);
    std::fs::write(
        fixture.root.join("semaprax.toml"),
        MANIFEST.replace("source-command.v1", "source-command.resource-output.v1"),
    )
    .unwrap();
    let output = fixture.cli(&[
        "test",
        "--target",
        "native",
        "--native-timeout-ms",
        "2000",
        "--native-max-output-bytes",
        "1024",
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let envelope = json(&output);
    assert!(envelope["cases"][0]["outcome"]
        .as_str()
        .unwrap()
        .contains("exceeded 1024 output bytes"));
    fixture.scratch_empty();
}

#[path = "native_test/recovery.rs"]
mod recovery;

#[path = "native_test/diagnostic_capture.rs"]
mod diagnostic_capture;

/// A library ships as compiled code too, so its test module runs there.
#[test]
fn library_projects_run_their_tests_natively() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for (project, cases) in [
        ("examples/calculator-project", 1),
        ("examples/signed-decimal-project", 2),
        ("examples/catalog-normalizer-project", 15),
        ("examples/routed-agent-project", 1),
        ("std/auth", 1),
    ] {
        let output = cli(root, &["test", project, "--target", "native", "--json"]);
        assert!(output.status.success(), "{project}: {}", stderr(&output));
        let report: serde_json::Value = serde_json::from_str(&stdout(&output)).unwrap();
        assert_eq!(report["schema"], "semaprax.native-test.v1", "{project}");
        assert_eq!(report["passed"], true, "{project}");
        let reported = report["cases"].as_array().unwrap();
        assert_eq!(reported.len(), cases, "{project}");
        assert!(reported.iter().all(|case| case["result"] == 0), "{project}");
    }
}

#[test]
fn a_failing_library_contract_fails_its_native_test() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let project = "crates/semaprax-harness/tests/fixtures/workflow/downstream";
    let output = cli(root, &["test", project, "--target", "native"]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let message = stderr(&output);
    assert!(message.contains("failed ledger.tests.main"), "{message}");
}
