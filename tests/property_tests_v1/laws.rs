//! File-level laws (docs/FILE-LAWS-V1.md, #3013).
use super::*;

const FUNCTIONS: &str = r#"module test.laws;

@id("laws.add")
fn add(a: i64, b: i64) -> i64
{
    a + b
}

@id("laws.sub")
fn sub(a: i64, b: i64) -> i64
{
    a - b
}

@id("app.main")
fn main() -> i64
{
    0
}
"#;

const HOLDS: &str = r#"
@id("laws.add.commutes")
law add_commutes(a: i64, b: i64)
    requires -1000 <= a && a <= 1000 && -1000 <= b && b <= 1000
{
    add(a, b) == add(b, a)
}
"#;

const FAILS: &str = r#"
@id("laws.sub.commutes")
law sub_commutes(a: i64, b: i64)
{
    sub(a, b) == sub(b, a)
}
"#;

const UNDECIDED: &str = r#"
@id("laws.never")
law never(a: i64)
    requires a > 5 && a < 5
{
    add(a, 0) == a
}
"#;

fn file(laws: &[&str]) -> temp_source::TempSource {
    temp_source::write_temp(&format!("{FUNCTIONS}{}", laws.concat()))
}

fn test_file(path: &Path, arguments: &[&str]) -> (Option<i32>, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("test")
        .arg(path)
        .args(arguments)
        .output()
        .unwrap();
    (
        output.status.code(),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

#[test]
fn a_law_keeps_its_form_and_its_identity() {
    let source = format!("{FUNCTIONS}{HOLDS}{FAILS}");
    let program = semaprax::parse(&source, "laws.spx").unwrap();
    assert_eq!(semaprax::format::canonical(&program), source);
    assert!(program.functions[3].is_law());
    assert!(!program.functions[0].is_law());
    let graph: Value = serde_json::from_str(&semaprax::graph::to_json(&program).unwrap()).unwrap();
    assert_eq!(
        graph["laws"],
        serde_json::json!(["laws.add.commutes", "laws.sub.commutes"])
    );
    // Without a law the graph has no such member.
    let plain = semaprax::parse(FUNCTIONS, "laws.spx").unwrap();
    assert!(!semaprax::graph::to_json(&plain)
        .unwrap()
        .contains("\"laws\":["));
}

#[test]
fn wrong_forms_are_refused_and_the_word_stays_a_name() {
    for (law, message) in [
        ("law f(a: i64) { a == a }", "a law needs an explicit `@id`"),
        (
            "@id(\"f\") law fn f(a: i64) -> bool { a == a }",
            "a law is written without `fn`",
        ),
        (
            "@id(\"f\") law f(a: i64) -> bool { a == a }",
            "a law has no result type",
        ),
        (
            "@id(\"f\") law f(a: i64) ensures result { a == a }",
            "a law has no `ensures`",
        ),
        (
            "@id(\"f\") law f(a: i64) uses { clock.read } { a == a }",
            "a law cannot use effects",
        ),
        (
            "@id(\"f\") law f(result: i64) { result == 0 }",
            "cannot be named `result`",
        ),
        (
            "@id(\"f\") law relational(a: i64) { a == a }",
            "expected `fn`",
        ),
        ("@id(\"f\") law f<T>(a: T) { true }", "expected `fn`"),
    ] {
        let error = semaprax::parse(&format!("{FUNCTIONS}{law}\n"), "laws.spx").unwrap_err();
        assert_eq!(error.code, "SPX-P104", "{law}: {error:?}");
        assert!(error.message.contains(message), "{law}: {error:?}");
    }
    let named = "module names;\n\n@id(\"names.f\")\nfn f(law: bool) -> bool\n    requires law\n    ensures (result)\n{\n    law\n}\n";
    let program = semaprax::parse(named, "names.spx").unwrap();
    assert!(!program.functions[0].is_law());
}

#[test]
fn properties_reports_the_proposition() {
    let path = file(&[HOLDS, FAILS]);
    let report = generate_value(&path, &PropertyTestOptions::default());
    let holds = function_entry(&report, "add_commutes");
    assert_eq!(holds["ensures"][0]["text"], "add(a, b) == add(b, a)");
    assert_eq!(holds["discharged_cases"], 64);
    assert!(holds["counterexample"].is_null());
    let fails = function_entry(&report, "sub_commutes");
    assert_eq!(fails["counterexample"]["text"], "sub(a, b) == sub(b, a)");
}

#[test]
fn test_samples_the_laws_of_a_file() {
    let path = file(&[HOLDS]);
    let held = "law laws.add.commutes held on 64 samples, not proved\n";
    assert_eq!(
        test_file(&path, &[]),
        (Some(0), held.to_owned(), String::new())
    );

    let path = file(&[HOLDS, FAILS, UNDECIDED]);
    let (code, stdout, stderr) = test_file(&path, &[]);
    assert_eq!(code, Some(1), "{stderr}");
    assert_eq!(stdout, held);
    assert!(
        stderr.contains("failed laws.sub.commutes: `sub(a, b) == sub(b, a)` is false for a = "),
        "{stderr}"
    );
    assert!(
        stderr.contains("failed laws.never: no sample decided"),
        "{stderr}"
    );
    assert!(stderr.ends_with("laws failed: 2 of 3\n"), "{stderr}");

    let (code, stdout, _) = test_file(&path, &["--summary"]);
    assert_eq!(code, Some(1));
    assert_eq!(stdout, "laws 1 passed 2 failed\n");

    let (code, stdout, _) = test_file(&path, &["--json"]);
    assert_eq!(code, Some(1));
    let report: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["passed"], false);
    assert_eq!(report["laws"][0]["passed"], true);
    assert_eq!(report["laws"][0]["held"], 64);
    assert_eq!(report["laws"][1]["passed"], false);
    assert_eq!(report["laws"][2]["filtered"], 64);
}
