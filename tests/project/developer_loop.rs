use crate::cli_fixture::{calculator as fixture, cli, replace_exactly_once};
use crate::image_project::inventory;
use crate::report_digest::domain_digest;
use crate::standalone_cli::{stderr, stdout};

fn replay_payload_digest(envelope: &str) -> String {
    let marker = ",\"payload_digest\":";
    let offset = envelope.rfind(marker).unwrap();
    let payload = format!("{}}}", &envelope[..offset]);
    domain_digest(
        b"semaprax.project-execution.payload.v1\0",
        payload.as_bytes(),
    )
}

#[test]
fn project_run_and_test_use_the_authenticated_in_process_closures_without_writes() {
    let fixture = fixture("success");
    let before = inventory(&fixture.root);

    let run = cli(&fixture.root, &["run"]);
    assert!(run.status.success(), "run failed: {}", stderr(&run));
    assert_eq!(stdout(&run), "42\n");
    assert!(run.stderr.is_empty());

    let manifest = fixture.root.join("semaprax.toml");
    let explicit = cli(
        &fixture.root,
        &["run", "--manifest-path", manifest.to_str().unwrap()],
    );
    assert!(
        explicit.status.success(),
        "explicit run failed: {}",
        stderr(&explicit)
    );
    assert_eq!(stdout(&explicit), "42\n");

    let test = cli(&fixture.root, &["test", "semaprax.toml"]);
    assert!(test.status.success(), "test failed: {}", stderr(&test));
    assert_eq!(stdout(&test), "project tests passed\n");
    assert!(test.stderr.is_empty());

    assert_eq!(inventory(&fixture.root), before);
}

#[test]
fn manifest_test_result_controls_test_status_without_affecting_entry_run() {
    let fixture = fixture("failure");
    let tests = fixture.root.join("src/tests.spx");
    let source = std::fs::read_to_string(&tests).unwrap();
    std::fs::write(
        &tests,
        replace_exactly_once(
            &source,
            "if add(19, 23) == 42 && subtract(23, 19) == 4 && multiply(6, 7) == 42 && divide(84, 2) == 42 && is_negative(-1) && not(false) { 0 } else { 1 }",
            "7",
        ),
    )
    .unwrap();
    let before = inventory(&fixture.root);

    let test = cli(&fixture.root, &["test"]);
    assert_eq!(test.status.code(), Some(1));
    assert!(stdout(&test).is_empty());
    assert_eq!(
        stderr(&test),
        "failed calculator.tests.main: returned 7\n\
         project tests failed: main plus 0 of 0 named cases in calculator.tests\n\
         \x20 help: a test passes by returning 0; a nonzero return is the failing check's code or count, \
         so give each check its own `fn test_<name>() -> i64` in the test module to have it reported by name\n"
    );

    let run = cli(&fixture.root, &["run"]);
    assert!(run.status.success(), "entry run failed: {}", stderr(&run));
    assert_eq!(stdout(&run), "42\n");
    assert_eq!(inventory(&fixture.root), before);
}

#[test]
fn canonical_json_binds_the_authenticated_subject_and_distinct_outcomes() {
    let fixture = fixture("json");
    let first = cli(&fixture.root, &["run", "--json"]);
    let second = cli(&fixture.root, &["run", "--json"]);
    assert!(
        first.status.success(),
        "JSON run failed: {}",
        stderr(&first)
    );
    assert_eq!(first.stdout, second.stdout);
    let run: serde_json::Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(run["schema"], "semaprax.project-execution.v1");
    assert_eq!(run["project_schema"], "semaprax.project.v1");
    assert_eq!(run["project"], "calculator");
    assert_eq!(run["role"], "entry");
    assert_eq!(run["module"], "calculator.app");
    assert_eq!(run["stable_id"], "calculator.app.main");
    assert_eq!(run["outcome"]["kind"], "returned");
    assert_eq!(run["outcome"]["value"], "42");
    assert!(run["project_revision"]
        .as_str()
        .unwrap()
        .starts_with("sha256:"));
    assert!(run["workspace_revision"]
        .as_str()
        .unwrap()
        .starts_with("sha256:"));
    assert!(run["payload_digest"]
        .as_str()
        .unwrap()
        .starts_with("sha256:"));
    assert_eq!(
        run["payload_digest"],
        replay_payload_digest(stdout(&first).trim_end())
    );

    let exhausted = cli(&fixture.root, &["test", "--json", "--max-steps", "1"]);
    assert_eq!(exhausted.status.code(), Some(1));
    assert!(exhausted.stderr.is_empty());
    let exhausted: serde_json::Value = serde_json::from_slice(&exhausted.stdout).unwrap();
    assert_eq!(exhausted["role"], "test");
    assert_eq!(exhausted["module"], "calculator.tests");
    assert_eq!(exhausted["stable_id"], "calculator.tests.main");
    assert_eq!(exhausted["outcome"]["kind"], "fuel_exhausted");
    assert_eq!(exhausted["fuel"]["max_steps"], 1);
}

#[test]
fn language_failure_is_not_misreported_as_fuel_or_test_assertion_failure() {
    let fixture = fixture("language-failure");
    let app = fixture.root.join("src/app.spx");
    let source = std::fs::read_to_string(&app).unwrap();
    std::fs::write(
        &app,
        replace_exactly_once(
            &source,
            "add(multiply(6, 7), subtract(divide(4, 2), 2))",
            "divide(1, 0)",
        ),
    )
    .unwrap();

    let output = cli(&fixture.root, &["run", "--json"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    let execution: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(execution["outcome"]["kind"], "language_failure");
    assert_eq!(
        execution["outcome"]["status"]["domain_id"],
        "semaprax.contract.v1"
    );
    assert_ne!(execution["outcome"]["kind"], "fuel_exhausted");
}

const NAMED_CASES: &str = "
@id(\"calculator.tests.test_add\")
fn test_add() -> i64
{
    if add(1, 2) == 3 { 0 } else { 1 }
}

@id(\"calculator.tests.test_subtract\")
fn test_subtract() -> i64
{
    if subtract(1, 2) == 0 { 0 } else { 2 }
}

@id(\"calculator.tests.test_divide_by_zero\")
fn test_divide_by_zero() -> i64
{
    divide(7, 0)
}

@id(\"calculator.tests.test_helper\")
fn test_helper(value: i64) -> i64
{
    value
}
";

/// Every zero-parameter `i64` function named `test_*` in the declared test
/// module runs on its own; `main` keeps deciding exactly as before. The human
/// report names each failing case with its outcome, and the JSON envelope gains
/// an additive `cases` array that replays under the same payload digest and
/// verifies through the public route.
#[test]
fn named_test_cases_are_executed_and_reported_individually() {
    let fixture = fixture("named-cases");
    let tests = fixture.root.join("src/tests.spx");
    let source = std::fs::read_to_string(&tests).unwrap();
    std::fs::write(&tests, format!("{source}{NAMED_CASES}")).unwrap();
    let before = inventory(&fixture.root);

    let test = cli(&fixture.root, &["test"]);
    assert_eq!(test.status.code(), Some(1));
    assert!(stdout(&test).is_empty());
    assert_eq!(
        stderr(&test),
        "note: `test_helper` is not a test case: it takes parameters; a case is `fn test_<name>()` without parameters\n\
         failed calculator.tests.test_divide_by_zero: language status {\"schema\":\"semaprax.status.v1\",\"domain_id\":\"semaprax.contract.v1\",\"code\":1,\"class\":\"contract\",\"retryable\":false}\n\
         \x20 contract: requires right != 0 in calculator.divide\n\
         \x20 arguments: left = 7, right = 0\n\
         failed calculator.tests.test_subtract: returned 2\n\
         \x20 condition: subtract(1, 2) == 0 was false at src/tests.spx:24:5\n\
         \x20 values: left = -1, right = 0\n\
         project tests failed: 2 of 3 named cases in calculator.tests\n\
         \x20 help: a test passes by returning 0; a nonzero return is the failing check's code or count\n"
    );

    let json = cli(&fixture.root, &["test", "--json"]);
    assert_eq!(json.status.code(), Some(1));
    assert!(json.stderr.is_empty());
    let envelope = stdout(&json);
    semaprax::project::verify_execution_envelope(envelope.trim_end()).unwrap();
    let value: serde_json::Value = serde_json::from_str(envelope).unwrap();
    assert_eq!(value["schema"], "semaprax.project-execution.v1");
    assert_eq!(value["stable_id"], "calculator.tests.main");
    assert_eq!(value["outcome"]["value"], "0");
    assert_eq!(
        value["payload_digest"],
        replay_payload_digest(envelope.trim_end())
    );
    let cases = value["cases"].as_array().unwrap();
    assert_eq!(
        cases
            .iter()
            .map(|case| case["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["test_add", "test_divide_by_zero", "test_subtract"],
        "cases follow stable-identity order and `test_helper(value)` is not a case"
    );
    assert_eq!(cases[0]["stable_id"], "calculator.tests.test_add");
    assert_eq!(cases[0]["outcome"]["value"], "0");
    assert_eq!(cases[0]["fuel"]["max_steps"], value["limits"]["max_steps"]);
    assert_eq!(cases[1]["outcome"]["kind"], "language_failure");
    assert_eq!(
        cases[1]["outcome"]["failure"]["function"],
        "calculator.divide"
    );
    assert_eq!(cases[1]["outcome"]["failure"]["phase"], "requires");
    assert_eq!(cases[1]["outcome"]["failure"]["clause"], "right != 0");
    assert_eq!(
        cases[1]["outcome"]["failure"]["arguments"],
        serde_json::json!([
            {"name": "left", "type": "i64", "value": "7"},
            {"name": "right", "type": "i64", "value": "0"},
        ])
    );
    assert_eq!(cases[2]["outcome"]["value"], "2");

    assert_eq!(inventory(&fixture.root), before, "test runs write nothing");

    // Fixing the two cases passes the command and reports the case count.
    let source = std::fs::read_to_string(&tests).unwrap();
    let source = replace_exactly_once(&source, "divide(7, 0)", "divide(7, 7) - 1");
    let source = replace_exactly_once(&source, "subtract(1, 2) == 0", "subtract(1, 2) == -1");
    std::fs::write(&tests, source).unwrap();
    let before = inventory(&fixture.root);
    let passed = cli(&fixture.root, &["test"]);
    assert!(passed.status.success(), "{}", stderr(&passed));
    assert_eq!(stdout(&passed), "project tests passed (3 named cases)\n");
    let passed_json = cli(&fixture.root, &["test", "--json"]);
    assert!(passed_json.status.success());
    let value: serde_json::Value = serde_json::from_slice(&passed_json.stdout).unwrap();
    assert_eq!(value["cases"].as_array().unwrap().len(), 3);

    // A test module without named cases keeps the exact legacy envelope shape
    // apart from the always-present, empty `cases` array.
    let run = cli(&fixture.root, &["run", "--json"]);
    let run: serde_json::Value = serde_json::from_slice(&run.stdout).unwrap();
    assert!(run.get("cases").is_none(), "entry envelopes carry no cases");
    assert_eq!(inventory(&fixture.root), before);
}

/// A violated `requires` inside `semaprax run` names the function, the clause,
/// and the call's arguments in both projections while the status object stays
/// exactly what every backend reports.
#[test]
fn contract_failure_names_the_function_clause_and_arguments() {
    let fixture = fixture("contract-detail");
    let app = fixture.root.join("src/app.spx");
    let source = std::fs::read_to_string(&app).unwrap();
    std::fs::write(
        &app,
        replace_exactly_once(
            &source,
            "add(multiply(6, 7), subtract(divide(4, 2), 2))",
            "divide(1, 0)",
        ),
    )
    .unwrap();

    let run = cli(&fixture.root, &["run"]);
    assert_eq!(run.status.code(), Some(1));
    assert!(stdout(&run).is_empty());
    assert_eq!(
        stderr(&run),
        "error: a `requires` precondition was false\n\
         project execution failed with language status {\"schema\":\"semaprax.status.v1\",\"domain_id\":\"semaprax.contract.v1\",\"code\":1,\"class\":\"contract\",\"retryable\":false}\n\
         \x20 contract: requires right != 0 in calculator.divide\n\
         \x20 arguments: left = 1, right = 0\n"
    );

    let json = cli(&fixture.root, &["run", "--json"]);
    assert_eq!(json.status.code(), Some(1));
    assert!(json.stderr.is_empty());
    let envelope = stdout(&json);
    semaprax::project::verify_execution_envelope(envelope.trim_end()).unwrap();
    let value: serde_json::Value = serde_json::from_str(envelope).unwrap();
    assert_eq!(value["outcome"]["kind"], "language_failure");
    assert_eq!(
        value["outcome"]["status"],
        serde_json::json!({
            "schema": "semaprax.status.v1",
            "domain_id": "semaprax.contract.v1",
            "code": 1,
            "class": "contract",
            "retryable": false,
        })
    );
    assert_eq!(
        value["outcome"]["failure"],
        serde_json::json!({
            "function": "calculator.divide",
            "phase": "requires",
            "clause": "right != 0",
            "arguments": [
                {"name": "left", "type": "i64", "value": "1"},
                {"name": "right", "type": "i64", "value": "0"},
            ],
        })
    );
    assert_eq!(
        value["payload_digest"],
        replay_payload_digest(envelope.trim_end())
    );
}

#[test]
fn runtime_status_arithmetic_explanation_preserves_machine_envelopes() {
    let fixture = fixture("runtime-status");
    let app = fixture.root.join("src/app.spx");
    let source = std::fs::read_to_string(&app).unwrap();
    std::fs::write(
        &app,
        replace_exactly_once(&source, "multiply(6, 7)", "multiply(6, 7) / subtract(1, 1)"),
    )
    .unwrap();
    let tests = fixture.root.join("src/tests.spx");
    let mut source = std::fs::read_to_string(&tests).unwrap();
    source.push_str("\n@id(\"calculator.tests.test_remainder\")\nfn test_remainder() -> i64\n{\n    8 % subtract(2, 2)\n}\n");
    std::fs::write(tests, source).unwrap();
    let before = inventory(&fixture.root);
    for (command, code, meaning) in [
        ("run", 4, "division by zero"),
        ("test", 6, "remainder by zero"),
    ] {
        let human = cli(&fixture.root, &[command]);
        assert_eq!(human.status.code(), Some(1), "{human:?}");
        assert!(human.stdout.is_empty());
        assert!(
            stderr(&human).contains(&format!("}} ({meaning})\n")),
            "{}",
            stderr(&human)
        );

        let json = cli(&fixture.root, &[command, "--json"]);
        assert_eq!(json.status.code(), Some(1));
        assert!(json.stderr.is_empty());
        let envelope = stdout(&json).trim_end();
        semaprax::project::verify_execution_envelope(envelope).unwrap();
        assert!(!envelope.contains(meaning));
        let report: serde_json::Value = serde_json::from_str(envelope).unwrap();
        let outcome = if command == "run" {
            &report["outcome"]
        } else {
            &report["cases"][0]["outcome"]
        };
        assert_eq!(outcome["kind"], "language_failure");
        assert_eq!(outcome["status"]["domain_id"], "semaprax.arithmetic.v1");
        assert_eq!(outcome["status"]["code"], code);
    }
    assert_eq!(before, inventory(&fixture.root));
}

#[path = "developer_loop/affected.rs"]
mod affected;
/// A fault names the module it happened in, which is not the entry or the test
/// module here, with the operands and the position of the expression.
#[test]
fn a_fault_in_another_module_is_located_in_that_module() {
    let fixture = fixture("fault-location");
    let core = fixture.root.join("src/core.spx");
    let source = std::fs::read_to_string(&core).unwrap();
    let text = "left * right";
    let line = source.lines().position(|line| line.contains(text)).unwrap() + 1;
    let place = format!(
        "\x20 fault: {text} in calculator.multiply\n\
         \x20 operands: 9223372036854775807 * 7\n\
         \x20 source: src/core.spx:{line}:5\n"
    );
    let app = fixture.root.join("src/app.spx");
    let entry = std::fs::read_to_string(&app).unwrap();
    std::fs::write(
        &app,
        replace_exactly_once(&entry, "multiply(6, 7)", "multiply(9223372036854775807, 7)"),
    )
    .unwrap();
    let tests = fixture.root.join("src/tests.spx");
    let mut cases = std::fs::read_to_string(&tests).unwrap();
    cases.push_str("\n@id(\"calculator.tests.test_large\")\nfn test_large() -> i64\n{\n    multiply(9223372036854775807, 7)\n}\n");
    std::fs::write(tests, cases).unwrap();
    for command in ["run", "test"] {
        let human = cli(&fixture.root, &[command]);
        assert_eq!(human.status.code(), Some(1), "{human:?}");
        assert!(
            stderr(&human).contains(&format!("(multiplication overflow)\n{place}")),
            "{}",
            stderr(&human)
        );
        let json = cli(&fixture.root, &[command, "--json"]);
        assert!(json.stderr.is_empty());
        let envelope = stdout(&json).trim_end();
        semaprax::project::verify_execution_envelope(envelope).unwrap();
        assert!(!envelope.contains("left * right"));
    }
}

#[path = "developer_loop/selection.rs"]
mod selection;
#[path = "developer_loop/verdict.rs"]
mod verdict;

const DECIDED_CASES: &str = r#"
@id("calculator.tests.test_a")
fn test_a() -> i64
{
    assert(add(1, 1) == 2);
    assert_eq(add(2, 2), 5);
    0
}

@id("calculator.tests.test_b")
fn test_b() -> i64
{
    assert(add(1, 1) == 2 && multiply(2, 2) < add(1, 2) && not(false));
    0
}

@id("calculator.tests.test_c")
fn test_c() -> i64
{
    let name = "Ada";
    if name != "Eve" { return 7; }
    0
}

@id("calculator.tests.test_d")
fn test_d() -> i64
{
    if not(is_negative(-1)) { 0 } else { 3 }
}

@id("calculator.tests.test_e")
fn test_e() -> i64
{
    let first = if add(1, 1) == 3 { 0 } else { 1 };
    let second = if add(1, 1) == 2 { 0 } else { 2 };
    first + second
}
"#;

/// A failed test shows the condition that ended it and both compared values.
/// A result built from several conditions names none of them.
#[test]
fn failed_cases_show_the_deciding_condition_and_both_sides() {
    let fixture = fixture("decided-cases");
    let tests = fixture.root.join("src/tests.spx");
    let source = std::fs::read_to_string(&tests).unwrap();
    std::fs::write(&tests, format!("{source}{DECIDED_CASES}")).unwrap();

    // Projects run canonical source, where an assertion is an ordinary `if`.
    let refused = cli(&fixture.root, &["test"]);
    assert!(
        stderr(&refused).contains("SPX-G170"),
        "{}",
        stderr(&refused)
    );
    let formatted = cli(&fixture.root, &["fmt", "."]);
    assert!(formatted.status.success(), "{}", stderr(&formatted));
    let canonical = std::fs::read_to_string(&tests).unwrap();
    let at = |text: &str| {
        let line = canonical
            .lines()
            .position(|line| line.contains(text))
            .unwrap_or_else(|| panic!("{text}\n{canonical}"));
        let column = canonical.lines().nth(line).unwrap().find(text).unwrap();
        format!("src/tests.spx:{}:{}", line + 1, column + 1)
    };

    let test = cli(&fixture.root, &["test"]);
    assert_eq!(test.status.code(), Some(1));
    assert!(stdout(&test).is_empty());
    let expected = format!(
        "failed calculator.tests.test_a: returned 2\n\
         \x20 condition: add(2, 2) != 5 was true at {}\n\
         \x20 values: left = 4, right = 5\n\
         failed calculator.tests.test_b: returned 1\n\
         \x20 condition: !(add(1, 1) == 2 && multiply(2, 2) < add(1, 2) && not(false)) was true at {}\n\
         \x20 values: left = 4, right = 3 in multiply(2, 2) < add(1, 2)\n\
         failed calculator.tests.test_c: returned 7\n\
         \x20 condition: name != \"Eve\" was true at {}\n\
         \x20 values: left = \"Ada\", right = \"Eve\"\n\
         failed calculator.tests.test_d: returned 3\n\
         \x20 condition: not(is_negative(-1)) was false at {}\n\
         failed calculator.tests.test_e: returned 1\n\
         project tests failed: 5 of 5 named cases in calculator.tests\n",
        at("if add(2, 2) != 5"),
        at("if !(add(1, 1) == 2 && "),
        at("if name != "),
        at("if not(is_negative"),
    );
    let report = stderr(&test);
    assert!(report.starts_with(&expected), "{report}\n---\n{expected}");

    // Machine envelopes keep their exact members.
    let json = cli(&fixture.root, &["test", "--json"]);
    assert!(json.stderr.is_empty());
    let envelope = stdout(&json);
    semaprax::project::verify_execution_envelope(envelope.trim_end()).unwrap();
    let value: serde_json::Value = serde_json::from_str(envelope).unwrap();
    assert_eq!(
        value["cases"][0]["outcome"],
        serde_json::json!({"kind": "returned", "type": "i64", "value": "2"})
    );
}

#[test]
fn project_call_depth_failures_keep_each_denied_callee_and_leave_json_unchanged() {
    let fixture = fixture("case-depth");
    let core = fixture.root.join("src/core.spx");
    let mut source = std::fs::read_to_string(&core).unwrap();
    source.push_str(
        r#"
@id("trace.first")
fn left() -> i64 { 1 + left() }

@id("trace.second")
fn right() -> i64 { 1 + right() }
"#,
    );
    std::fs::write(&core, source).unwrap();
    std::fs::write(
        fixture.root.join("src/tests.spx"),
        r#"module calculator.tests;
use function @id("trace.first") from calculator.core as left;
use function @id("trace.second") from calculator.core as right;

@id("calculator.tests.main")
fn main() -> i64 { 0 }
@id("wrap.first")
fn via_left() -> i64 { left() }
@id("wrap.second")
fn via_right() -> i64 { right() }
@id("test.first")
fn test_first() -> i64 { via_left() }
@id("test.second")
fn test_second() -> i64 { via_right() }
@id("test.third")
fn test_third() -> i64 { 0 }
"#,
    )
    .unwrap();
    let formatted = cli(&fixture.root, &["fmt", "."]);
    assert!(formatted.status.success(), "{}", stderr(&formatted));
    let before = inventory(&fixture.root);
    let canonical = std::fs::read_to_string(&core).unwrap();
    let line = |prefix: &str| {
        canonical
            .lines()
            .position(|line| line.starts_with(prefix))
            .unwrap()
            + 1
    };

    let test = cli(&fixture.root, &["test"]);
    assert_eq!(test.status.code(), Some(1));
    assert!(test.stdout.is_empty());
    assert_eq!(
        stderr(&test),
        format!(
            "failed test.first: call-depth bound exceeded\n\
             \x20 refused call to fn left @id(\"trace.first\") at src/core.spx:{}:1\n\
             failed test.second: call-depth bound exceeded\n\
             \x20 refused call to fn right @id(\"trace.second\") at src/core.spx:{}:1\n\
             project tests failed: 2 of 3 named cases in calculator.tests\n\
             \x20 help: a test passes by returning 0; a nonzero return is the failing check's code or count\n",
            line("fn left("),
            line("fn right("),
        )
    );
    let summary = cli(&fixture.root, &["test", "--summary"]);
    assert_eq!(summary.status.code(), Some(1));
    assert!(summary.stderr.is_empty());
    assert_eq!(stdout(&summary), "suite 2 passed 2 failed 0 skipped\n");

    let json = cli(&fixture.root, &["test", "--json", "--max-steps", "2048"]);
    assert_eq!(json.status.code(), Some(1));
    assert!(json.stderr.is_empty());
    let envelope = stdout(&json);
    semaprax::project::verify_execution_envelope(envelope.trim_end()).unwrap();
    let value: serde_json::Value = serde_json::from_str(envelope).unwrap();
    assert_eq!(
        value["payload_digest"],
        replay_payload_digest(envelope.trim_end())
    );
    // Two wrapper blocks and calls, then block, addition, literal and call
    // per admitted recursive frame. The host stack guard can stop early.
    let used = value["cases"][0]["fuel"]["steps_used"].as_u64().unwrap();
    assert!((8..=1020).contains(&used) && used.is_multiple_of(4));
    let expected = format!(
        concat!(
            r#""cases":[{{"stable_id":"test.first","name":"test_first","#,
            r#""fuel":{{"steps_used":{0},"max_steps":2048}},"outcome":{{"kind":"call_depth_exceeded"}}}},"#,
            r#"{{"stable_id":"test.second","name":"test_second","#,
            r#""fuel":{{"steps_used":{0},"max_steps":2048}},"outcome":{{"kind":"call_depth_exceeded"}}}},"#,
            r#"{{"stable_id":"test.third","name":"test_third","fuel":{{"steps_used":2,"max_steps":2048}},"#,
            r#""outcome":{{"kind":"returned","type":"i64","value":"0"}}}}]"#,
        ),
        used,
    );
    assert!(envelope.contains(&expected), "{envelope}");
    assert_eq!(inventory(&fixture.root), before);
}
