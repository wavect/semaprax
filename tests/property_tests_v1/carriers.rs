//! `match`, `Result` and `Option` results, stated sample domains and
//! `--strict` (#3013).
use super::*;

const CARRIERS: &str = r#"
module test.probe;

@id("probe.grade")
fn grade(score: i64) -> i64
    requires -1000 <= score && score <= 1000
    ensures result < 2
{
    match score {
        0 => 0,
        1..=5 => 1,
        _ => 2,
    }
}

@id("probe.checked")
fn checked(a: i64, b: i64) -> Result<i64, i64>
    ensures match result { Ok(v) => v == 0, Err(e) => e == 7, }
{
    if b == 0 { Err(7) } else { Ok(a / b) }
}

@id("probe.half")
fn half(a: i64) -> Option<i64>
    requires a >= -1000 && a <= 1000
{
    if a % 2 == 0 { Some(a / 2) } else { None }
}

@id("probe.deep")
fn deep(n: i64) -> i64 {
    if n <= 0 { 0 } else { 1 + deep(n - 1) }
}

@id("app.main")
fn main() -> i64 { 0 }
"#;

#[test]
fn match_and_carrier_results_are_analyzed() {
    let path = temp_source::write_temp(CARRIERS);
    let report = generate_value(&path, &PropertyTestOptions::default());
    for name in ["grade", "checked", "half", "deep", "main"] {
        assert_eq!(
            function_entry(&report, name)["outcome"],
            "analyzed",
            "{name}"
        );
    }
    assert_eq!(report["summary"]["functions_deferred"], 0);

    // A `match` body runs in the reference interpreter; -1, the third fixed
    // case, reaches `_ => 2`.
    let grade = function_entry(&report, "grade");
    assert_eq!(grade["counterexample"]["index"], 0);
    assert_eq!(grade["counterexample"]["arguments"][0]["value"], "-1");
    assert_eq!(grade["filtered_cases"], 0);

    // The false `ensures` of a `Result` function is its own counterexample,
    // not a failure of the generated calling function.
    let checked = function_entry(&report, "checked");
    assert_eq!(checked["signature"]["result"], "Result<i64, i64>");
    assert_eq!(checked["counterexample"]["index"], 0);
    assert_eq!(checked["counterexample"]["arguments"][0]["value"], "1");
    assert_eq!(checked["counterexample"]["result"], "Ok(1)");

    // Both ends are stated, so no candidate is filtered.
    let half = function_entry(&report, "half");
    assert_eq!(half["signature"]["result"], "Option<i64>");
    assert_eq!(half["cases_attempted"], 64);
    assert_eq!(half["filtered_cases"], 0);
    assert_eq!(half["discharged_cases"], 64);
    assert!(half["counterexample"].is_null());
}

/// #3071: an input that meets `requires` and stops the function is a witness.
#[test]
fn strict_names_a_function_that_an_admitted_input_stops() {
    let source = |guard: &str| {
        format!(
            "module test.probe;\n\n@id(\"probe.avg\")\nfn avg(total: i64, count: i64) -> i64\n{guard}{{\n    total / count\n}}\n\n@id(\"app.main\")\nfn main() -> i64 {{ 0 }}\n"
        )
    };
    let failures = |guard: &str| {
        let path = temp_source::write_temp(&source(guard));
        let report = properties::generate(&path, &PropertyTestOptions::default()).unwrap();
        properties::strict_failures(&report)
    };
    assert_eq!(
        failures(""),
        [
            "`avg` stops for an input that meets its `requires` (division_by_zero); state the \
          condition in `requires` or handle the case"
        ]
    );
    // No sampled input that meets the guard stops it: nothing is claimed.
    let guard = "    requires -1000 <= total && total <= 1000 && 0 < count && count <= 1000\n";
    assert!(failures(guard).is_empty());
}

#[test]
fn strict_names_deferred_functions_and_exceeded_call_depth() {
    let path = temp_source::write_temp(CARRIERS);
    let report = properties::generate(&path, &PropertyTestOptions::default()).unwrap();
    assert_eq!(
        properties::strict_failures(&report),
        ["`deep` has a case with call_depth_exceeded"]
    );

    let deferred = temp_source::write_temp(
        "module test.probe;\n\n@id(\"probe.generic\")\nfn generic<T>(value: T) -> T { value }\n\n@id(\"app.main\")\nfn main() -> i64 { 0 }\n",
    );
    let report = properties::generate(&deferred, &PropertyTestOptions::default()).unwrap();
    assert_eq!(
        properties::strict_failures(&report),
        ["`generic` is deferred (generic_function)"]
    );

    let run = |path: &Path, strict: bool| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_semaprax"));
        command.arg("properties").arg(path);
        if strict {
            command.arg("--strict");
        }
        command.output().unwrap()
    };
    let plain = run(&deferred, false);
    assert!(plain.status.success());
    let strict = run(&deferred, true);
    assert_eq!(strict.status.code(), Some(1));
    assert_eq!(
        strict.stdout, plain.stdout,
        "--strict prints the same report"
    );
    assert_eq!(
        String::from_utf8(strict.stderr).unwrap(),
        "properties --strict: `generic` is deferred (generic_function)\n"
    );
}

#[test]
fn stated_domains_cover_i32_u8_and_usize() {
    let path = temp_source::write_temp(
        "module test.probe;\n\n@id(\"probe.narrow\")\nfn narrow(a: i32, b: u8, n: usize) -> i32\n    requires a >= -5i32 && a < 6i32\n    requires b <= 3u8\n    requires n < 4usize\n{ a }\n\n@id(\"app.main\")\nfn main() -> i64 { 0 }\n",
    );
    let report = generate_value(&path, &PropertyTestOptions::default());
    let narrow = function_entry(&report, "narrow");
    assert_eq!(narrow["outcome"], "analyzed");
    assert_eq!(narrow["cases_attempted"], 64);
    assert_eq!(narrow["filtered_cases"], 0);
    assert_eq!(narrow["discharged_cases"], 64);
}

#[test]
fn guided_admits_match_and_carrier_results_over_typed_domains() {
    let path = guided_source(
        "(x: i64) -> i64 requires 0 <= x && x <= 7 ensures result < 2
        { match x { 0 => 0, 1..=5 => 1, _ => 2, } }",
    );
    let r = guided(&path, 8, 3);
    assert_eq!(r["mode"], "product");
    assert_eq!(r["passed"], 6);
    assert_eq!(r["observation"]["outcome"], "counterexample");
    assert_eq!(r["observation"]["case_index"], 6);
    assert_eq!(r["observation"]["ensures_index"], 0);

    let path = guided_source(
        "(x: u8) -> Option<u8> requires x <= 3u8
        ensures match result { Some(v) => v == x, None => x == 0u8, }
        { if x == 0u8 { None } else { Some(x) } }",
    );
    let r = guided(&path, 4, 0);
    assert_eq!(r["mode"], "product");
    assert_eq!(r["domains"][0]["type"], "u8");
    assert_eq!(r["domains"][0]["min"], "0u8");
    assert_eq!(r["domains"][0]["max"], "3u8");
    assert_eq!(r["domains"][0]["size"], "4");
    assert_eq!(r["passed"], 4);
    assert_eq!(r["complete"], true);
}

#[test]
fn a_file_that_defines_the_helper_name_says_so() {
    let path = temp_source::write_temp(
        "module test.probe;\n\n@id(\"probe.maybe\")\nfn maybe(a: i64) -> Option<i64> { if a > 0 { Some(a) } else { None } }\n\n@id(\"probe.helper\")\nfn semaprax_property_case(a: i64) -> i64 { a }\n\n@id(\"app.main\")\nfn main() -> i64 { 0 }\n",
    );
    let report = properties::generate(&path, &PropertyTestOptions::default()).unwrap();
    let value: Value = serde_json::from_str(&report).unwrap();
    let maybe = function_entry(&value, "maybe");
    assert_eq!(maybe["outcome"], "deferred");
    assert_eq!(maybe["reason"], "property_helper_defined");
    assert_eq!(
        properties::strict_failures(&report),
        ["`maybe` is deferred (property_helper_defined): rename `semaprax_property_case` or the identity `semaprax.property.case`, which the file defines"]
    );
}
