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
    // The guard names -1000 and 1000: four of the six values beside them meet
    // it, for `a`, for `b` and for both.
    let held = "law laws.add.commutes proved (body_paths): it holds wherever it returns a value; held on 64 samples and 12 inputs at its constants\n";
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

/// #3072: the law of the issue. The wrong branch holds ten values of `i64`.
const SHOP: &str = r#"module shop;

@id("shop.discount")
fn discount(total: i64) -> i64
{
    if total >= 5000 && total < 5010 {
        total + 1
    } else {
        if total > 100 {
            total - 10
        } else {
            total
        }
    }
}

@id("shop.fair")
fn fair(total: i64) -> i64
{
    if total > 100 {
        total - 10
    } else {
        total
    }
}

@id("shop.twice")
fn twice(n: i64) -> i64
{
    n * 2
}

@id("app.main")
fn main() -> i64
{
    0
}
"#;

const DISCOUNT: &str = r#"
@id("shop.law.discount")
law discount_never_adds(total: i64)
    requires total >= 0 && total <= 1000000
{
    discount(total) <= total
}
"#;

const FAIR: &str = r#"
@id("shop.law.fair")
law fair_never_adds(total: i64)
    requires total >= 0 && total <= 1000000
{
    fair(total) <= total
}
"#;

const GROWS: &str = r#"
@id("shop.law.grows")
law grows(n: i64)
    requires 0 <= n && n < 5
{
    twice(n) >= n
}
"#;

fn shop(laws: &[&str]) -> temp_source::TempSource {
    temp_source::write_temp(&format!("{SHOP}{}", laws.concat()))
}

#[test]
fn a_law_that_is_false_in_a_short_range_fails() {
    let path = shop(&[DISCOUNT]);
    let (code, stdout, stderr) = test_file(&path, &[]);
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    let failure = "failed shop.law.discount: `discount(total) <= total` is false for total = ";
    let witness = stderr
        .split(failure)
        .nth(1)
        .unwrap_or_else(|| panic!("{stderr}"));
    let total: i64 = witness.lines().next().unwrap().parse().unwrap();
    assert!((5000..5010).contains(&total), "{stderr}");

    let (code, stdout, _) = test_file(&path, &["--json"]);
    assert_eq!(code, Some(1));
    let report: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["laws"][0]["decision"], "refuted");
    // The seeded samples are the 64 they were and none of them is false.
    assert_eq!(report["laws"][0]["held"], 64);

    let report = generate_value(&path, &PropertyTestOptions::default());
    let entry = function_entry(&report, "discount_never_adds");
    assert_eq!(entry["cases_attempted"], 64);
    assert_eq!(entry["discharged_cases"], 64);
    assert!(!entry["counterexample"].is_null(), "{entry}");
}

#[test]
fn a_law_is_proved_refuted_or_undecided_by_name() {
    let path = shop(&[FAIR, GROWS]);
    let (code, stdout, stderr) = test_file(&path, &[]);
    assert_eq!(code, Some(0), "{stderr}");
    let lines: Vec<_> = stdout.lines().collect();
    assert!(
        lines[0].starts_with(
            "law shop.law.fair proved (body_paths): it holds wherever it returns a value; held on 64 samples and "
        ),
        "{stdout}"
    );
    // Of -1, 0, 1, 4, 5 and 6 the guard lets three through.
    assert_eq!(
        lines[1],
        "law shop.law.grows held on 64 samples and 3 inputs at its constants, not proved"
    );

    let (_, stdout, _) = test_file(&path, &["--json"]);
    let report: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["laws"][0]["decision"], "proved");
    assert_eq!(report["laws"][0]["proof"], "body_paths");
    assert_eq!(report["laws"][1]["decision"], "undecided");
    assert!(report["laws"][1]["proof"].is_null());
    assert_eq!(report["laws"][1]["held_at_constants"], 3);

    // The flag fails the undecided law and leaves the proved one.
    let (code, stdout, stderr) = test_file(&path, &["--fail-undecided"]);
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert!(stdout.starts_with("law shop.law.fair proved"), "{stdout}");
    assert!(
        stderr.contains("failed shop.law.grows: `twice(n) >= n` is undecided: it held on 64 samples and 3 inputs at its constants"),
        "{stderr}"
    );
    assert!(stderr.ends_with("laws failed: 1 of 2\n"), "{stderr}");
    let (code, _, stderr) = test_file(&shop(&[FAIR]), &["--fail-undecided"]);
    assert_eq!(code, Some(0), "{stderr}");
    let (code, _, stderr) = test_file(&path, &["--fail-undecided", "--target", "native"]);
    assert_eq!(code, Some(2));
    assert!(
        stderr.contains("--fail-undecided judges the laws"),
        "{stderr}"
    );
}

#[test]
fn the_verdict_says_what_the_requires_of_a_law_did() {
    let path = shop(&[FAIR, GROWS]);
    let source: &Path = &path;
    let output = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("check")
        .arg(source)
        .arg("--contract-verdict")
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap() + &String::from_utf8_lossy(&output.stderr);
    assert!(!text.contains("no test or sample evaluated it"), "{text}");
    assert!(
        text.contains("shop.law.grows requires[0]")
            && text.contains("the `requires` of this law let "),
        "{text}"
    );
    assert!(
        text.contains("`twice(n) >= n`: held on 64 sampled inputs and 3 inputs at its constants"),
        "{text}"
    );
    assert!(
        text.contains("`fair(total) <= total`: holds whenever the body returns (body_paths)"),
        "{text}"
    );
}
