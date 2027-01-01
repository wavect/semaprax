//! `match`, `Result` and `Option` results, stated sample domains and
//! `--strict` (#3013).
use super::*;

#[path = "carriers/record_match.rs"]
mod record_match;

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
        [
            "`grade` has a counterexample to ensures[0]",
            "`checked` has a counterexample to ensures[0]",
            "`deep` has a case with call_depth_exceeded",
        ]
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

#[test]
fn single_option_field_record_parameters_are_sampled() {
    let source = r#"module test.options;

@id("options.d")
record D { @id("options.d.v") v: Option<i64>, }
@id("options.wide")
record Wide { @id("options.wide.v") v: Option<i64>, @id("options.wide.other") other: i64, }

@id("options.good")
fn good(input: D) -> i64
    ensures result >= 0
{
    match input.v { Some(value) => if value == 0 { 1 } else { 2 }, None => 0, }
}

@id("options.bad")
fn bad(original: D) -> i64
    ensures result == 0
{
    match original.v { Some(value) => if value == 0 { 1 } else { 0 }, None => 0, }
}

@id("options.wide_input")
fn wide_input(input: Wide) -> i64 { 0 }

@id("app.main")
fn main() -> i64 { 0 }
"#;
    let path = temp_source::write_temp(source);
    let report = generate_value(&path, &PropertyTestOptions::default());
    let good = function_entry(&report, "good");
    assert_eq!(good["outcome"], "analyzed");
    assert_eq!(good["cases_attempted"], 64);
    assert_eq!(good["discharged_cases"], 64);
    assert!(good["counterexample"].is_null());

    let bad = function_entry(&report, "bad");
    assert_eq!(bad["outcome"], "analyzed");
    assert_eq!(
        bad["counterexample"]["arguments"],
        serde_json::json!([
            {"name": "original", "value": "D { v: Some(0) }"}
        ])
    );
    assert_eq!(bad["counterexample"]["result"], "1");
    assert_eq!(function_entry(&report, "wide_input")["outcome"], "analyzed");
}

#[test]
fn optional_text_witness_keeps_the_owned_record_and_never_claims_exhaustion() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("benchmarks/cross-language-v1/ailang/optional-field.spx");
    let id = "optional_field.empty_is_zero";
    let options = PropertyTestOptions::new(4, 8, 65536, 7).unwrap();
    let report = generate_value(&path, &options);
    assert_eq!(function_entry(&report, "always_one")["discharged_cases"], 4);
    let args = serde_json::json!([{"name":"d","value":"D { v: Some(\"\") }"}]);
    let bad = function_entry(&report, "empty_is_zero");
    assert_eq!(bad["signature"]["params"][0]["type"], "D");
    assert_eq!(bad["counterexample"]["arguments"], args);
    assert_eq!(bad["counterexample"]["result"], "0");
    let guided = properties::reduce_guided(&path, id, 7, 4, 8).unwrap();
    assert_eq!(
        guided,
        properties::reduce_guided(&path, id, 7, 4, 8).unwrap()
    );
    let guided: Value = serde_json::from_str(&guided).unwrap();
    assert_eq!(guided["mode"], "sample");
    assert_eq!(guided["complete"], false);
    assert!(guided["total"].is_null());
    assert_eq!(guided["passed"], 1);
    let ordinary: Value =
        serde_json::from_str(&properties::reduce_counterexample(&path, id, 7, 4, 8).unwrap())
            .unwrap();
    for row in [&guided, &ordinary] {
        let witness = &row["observation"];
        assert_eq!(witness["outcome"], "counterexample");
        assert_eq!(witness["case_index"], 1);
        assert_eq!(witness["original"]["arguments"], args);
        assert_eq!(witness["reduced"]["arguments"], args);
        assert_eq!(witness["reduced"]["result"], "0");
    }
    let good: Value = serde_json::from_str(
        &properties::reduce_guided(&path, "optional_field.always_one", 7, 4, 8).unwrap(),
    )
    .unwrap();
    assert_eq!(good["passed"], 4);
    assert_eq!(good["complete"], false);
    let mutation: Value =
        serde_json::from_str(&properties::mutate_results(&path, id, 7, 4, 8).unwrap()).unwrap();
    assert_eq!(mutation["observation"]["outcome"], "deferred");
}

#[test]
fn optional_arguments_distinguish_none_and_refuse_helper_collisions() {
    let source = r#"module optional;
@id("o.check")
fn probe(n: Option<i64>) -> bool
    ensures result
{
    match n { Some(_) => true, None => false, }
}
@id("app.main")
fn main() -> i64 { 0 }
"#;
    let path = temp_source::write_temp(source);
    let report = generate_value(&path, &PropertyTestOptions::default());
    let failure = &function_entry(&report, "probe")["counterexample"];
    assert_eq!(failure["arguments"][0]["value"], "None");
    assert_eq!(failure["result"], "false");
    let conflict = source.replace("app.main", "semaprax.property.case");
    let path = temp_source::write_temp(&conflict);
    let report = generate_value(&path, &PropertyTestOptions::default());
    assert_eq!(
        function_entry(&report, "probe")["reason"],
        "property_helper_defined"
    );
}

#[test]
fn optional_string_counterexample_is_a_checked_source_literal() {
    let source = r#"module optional_text;
@id("o.check")
fn probe(n: own Option<string>) -> i64
    ensures result != 4
{
    match own n { Some(text) => string_len(text), None => 0, }
}
@id("app.main")
fn main() -> i64 { 0 }
"#;
    let path = temp_source::write_temp(source);
    let options = PropertyTestOptions::new(12, 4, 65536, 7).unwrap();
    let report = generate_value(&path, &options);
    let counterexample = &function_entry(&report, "probe")["counterexample"];
    let spelling = counterexample["arguments"][0]["value"].as_str().unwrap();
    assert_eq!(spelling, r#"Some("\u{0}\n\"\\")"#);
    let replay = source.replace(
        "fn main() -> i64 { 0 }",
        &format!("fn main() -> i64 {{ probe({spelling}) }}"),
    );
    assert_ne!(source, replay);
    semaprax::check(&replay, Path::new("replay.spx")).unwrap();
}

#[test]
fn strict_cli_rejects_counterexamples_filtered_and_truncated_reports() {
    let run = |source: &str, options: &[&str]| {
        let path = temp_source::write_temp(source);
        let invoke = |strict: bool| {
            let mut command = Command::new(env!("CARGO_BIN_EXE_semaprax"));
            command
                .arg("properties")
                .arg(path.as_os_str())
                .args(options);
            if strict {
                command.arg("--strict");
            }
            command.output().unwrap()
        };
        (invoke(false), invoke(true))
    };
    let counterexample = r#"module property;
@id("property.bad") fn bad(x: i64) -> i64 ensures result == 0 { x }
@id("app.main") fn main() -> i64 { 0 }
"#;
    let filtered = r#"module property;
@id("property.filtered") fn filtered(x: i64) -> i64
    requires x < 0 && x > 0
    ensures result == x
{ x }
@id("app.main") fn main() -> i64 { 0 }
"#;
    let passing = r#"module property;
@id("property.good") fn good(x: i64) -> i64 ensures result == x { x }
@id("app.main") fn main() -> i64 { 0 }
"#;
    for (source, options, expected) in [
        (counterexample, &[][..], "counterexample"),
        (filtered, &[][..], "filtered"),
        (passing, &["--max-functions", "1"][..], "truncated"),
    ] {
        let (plain, strict) = run(source, options);
        assert_eq!(plain.status.code(), Some(0));
        assert_eq!(strict.status.code(), Some(1));
        assert_eq!(strict.stdout, plain.stdout);
        assert!(String::from_utf8_lossy(&strict.stderr).contains(expected));
    }
    let (plain, strict) = run(passing, &[]);
    assert_eq!(plain.status.code(), Some(0));
    assert_eq!(strict.status.code(), Some(0));
    assert_eq!(strict.stdout, plain.stdout);
    assert!(strict.stderr.is_empty());
}

#[test]
fn strict_counts_admitted_law_boundaries_and_detects_byte_truncation() {
    let source = r#"module probe;
@id("probe.boundary")
law boundary(x: i64) requires x % 10000 == 9973 { x != 1 }
@id("app.main")
fn main() -> i64 { 0 }
"#;
    let path = temp_source::write_temp(source);
    let options = PropertyTestOptions::new(1, 64, 65536, 7).unwrap();
    let report = properties::generate(&path, &options).unwrap();
    let value: Value = serde_json::from_str(&report).unwrap();
    let law = function_entry(&value, "boundary");
    assert_eq!(law["filtered_cases"], 1);
    assert_eq!(law["boundary_held"], 1);
    assert!(properties::strict_failures(&report).is_empty());

    let path = temp_source::write_temp(CARRIERS);
    let options = PropertyTestOptions::new(64, 64, 2048, 7).unwrap();
    let report = properties::generate(&path, &options).unwrap();
    assert!(properties::strict_failures(&report)
        .iter()
        .any(|failure| failure.contains("truncated (byte_budget)")));
}

#[test]
fn brief_properties_preserves_counterexamples_and_strict_results() {
    let source = r#"module property;
@id("property.bad") fn bad(x: i64) -> i64 ensures result == 0 { x }
@id("property.good") fn good(x: i64) -> i64 ensures result == x { x }
@id("app.main") fn main() -> i64 { 0 }
"#;
    let path = temp_source::write_temp(source);
    let run = |options: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .arg("properties")
            .arg(path.as_os_str())
            .args(options)
            .output()
            .unwrap()
    };
    for options in [&[][..], &["--max-functions", "1"][..]] {
        let full = run(options);
        let mut brief_options = options.to_vec();
        brief_options.push("--brief");
        let brief = run(&brief_options);
        assert_eq!(full.status.code(), Some(0));
        assert_eq!(brief.status.code(), Some(0));
        assert!(brief.stdout.len() < full.stdout.len());
        let full_json: Value = serde_json::from_slice(&full.stdout).unwrap();
        let brief_json: Value = serde_json::from_slice(&brief.stdout).unwrap();
        assert_eq!(brief_json["schema"], "semaprax.properties-brief.v1");
        assert_eq!(brief_json["seed"], full_json["seed"]);
        assert_eq!(brief_json["sha256"], full_json["source"]["sha256"]);
        assert_eq!(brief_json["summary"], full_json["summary"]);
        assert_eq!(brief_json["truncation"], full_json["truncation"]);
        let full_rows = full_json["functions"].as_array().unwrap();
        let brief_rows = brief_json["functions"].as_array().unwrap();
        assert_eq!(brief_rows.len(), full_rows.len());
        for (full_row, brief_row) in full_rows.iter().zip(brief_rows) {
            for field in [
                "stable_id",
                "outcome",
                "counterexample",
                "discharged_cases",
                "filtered_cases",
                "runtime_failures",
                "runtime_reasons",
            ] {
                assert_eq!(brief_row[field], full_row[field], "{field}");
            }
            assert_eq!(
                brief_row["ensures"].as_u64(),
                Some(full_row["ensures"].as_array().unwrap().len() as u64)
            );
        }
        assert!(!brief_rows[0]["counterexample"].is_null());
        let mut full_strict_options = options.to_vec();
        full_strict_options.push("--strict");
        brief_options.push("--strict");
        let strict_full = run(&full_strict_options);
        let strict_brief = run(&brief_options);
        assert_eq!(strict_full.status.code(), Some(1));
        assert_eq!(strict_brief.status.code(), Some(1));
        assert_eq!(strict_brief.stderr, strict_full.stderr);
        assert_eq!(strict_brief.stdout, brief.stdout);
    }
    let duplicate = run(&["--brief", "--brief"]);
    assert_eq!(duplicate.status.code(), Some(2));
    assert!(duplicate.stdout.is_empty());
}

#[test]
fn copy_record_samples_mixed_optional_presence_with_original_witness() {
    let source = r#"module options;
@id("options.mixed")
record Mixed { @id("options.flag") flag: bool, @id("options.first") first: Option<i64>, @id("options.second") second: Option<bool>, }
@id("options.none")
fn none(original: Mixed) -> i64 ensures result == 0 {
    match original.first { None => match original.second { None => 1, Some(_) => 0, }, Some(_) => 0, }
}
@id("options.both")
fn both(original: Mixed) -> i64 ensures result == 0 {
    match original.first { Some(_) => match original.second { Some(_) => 1, None => 0, }, None => 0, }
}
@id("options.first_only")
fn first_only(original: Mixed) -> i64 ensures result == 0 {
    match original.first { Some(_) => match original.second { None => 1, Some(_) => 0, }, None => 0, }
}
@id("options.second_only")
fn second_only(original: Mixed) -> i64 ensures result == 0 {
    match original.first { None => match original.second { Some(_) => 1, None => 0, }, Some(_) => 0, }
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    let path = temp_source::write_temp(source);
    let report = generate_value(&path, &PropertyTestOptions::default());
    for (name, first, second) in [
        ("none", "None", "None"),
        ("both", "Some(0)", "Some(false)"),
        ("first_only", "Some(0)", "None"),
        ("second_only", "None", "Some(false)"),
    ] {
        let entry = function_entry(&report, name);
        assert_eq!(entry["outcome"], "analyzed", "{name}");
        let failure = &entry["counterexample"];
        assert_eq!(failure["index"], 0);
        assert_eq!(failure["result"], "1");
        let arg = &failure["arguments"][0];
        assert_eq!(arg["name"], "original");
        let text = arg["value"].as_str().unwrap();
        let expected = [
            format!("Mixed {{ flag: true, first: {first}, second: {second} }}"),
            format!("Mixed {{ flag: false, first: {first}, second: {second} }}"),
        ];
        assert!(expected.iter().any(|value| value == text), "{name}: {text}");
    }
}

#[test]
fn optional_record_fields_keep_witness_and_never_claim_exhaustion() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("benchmarks/cross-language-v1/ailang/record_fields.spx");
    let id = "record_fields.dropped";
    let options = PropertyTestOptions::new(4, 8, 65536, 7).unwrap();
    let report = generate_value(&path, &options);
    assert_eq!(function_entry(&report, "always_one")["discharged_cases"], 4);
    let args = serde_json::json!([{"name":"d","value":"D { title: Some(\"\"), count: None, active: false }"}]);
    let bad = function_entry(&report, "dropped");
    assert_eq!(bad["signature"]["params"][0]["type"], "D");
    assert_eq!(bad["counterexample"]["arguments"], args);
    assert_eq!(bad["counterexample"]["result"], "0");
    let guided = properties::reduce_guided(&path, id, 7, 4, 8).unwrap();
    assert_eq!(
        guided,
        properties::reduce_guided(&path, id, 7, 4, 8).unwrap()
    );
    let guided: Value = serde_json::from_str(&guided).unwrap();
    assert_eq!(guided["mode"], "sample");
    assert_eq!(guided["complete"], false);
    assert!(guided["total"].is_null());
    assert_eq!(guided["passed"], 2);
    let ordinary: Value =
        serde_json::from_str(&properties::reduce_counterexample(&path, id, 7, 4, 8).unwrap())
            .unwrap();
    for row in [&guided, &ordinary] {
        let witness = &row["observation"];
        assert_eq!(witness["outcome"], "counterexample");
        assert_eq!(witness["case_index"], 2);
        assert_eq!(witness["original"]["arguments"], args);
        assert_eq!(witness["reduced"]["arguments"], args);
        assert_eq!(witness["reduced"]["result"], "0");
    }
    let good: Value = serde_json::from_str(
        &properties::reduce_guided(&path, "record_fields.always_one", 7, 4, 8).unwrap(),
    )
    .unwrap();
    assert_eq!(good["passed"], 4);
    assert_eq!(good["complete"], false);
    let mutation: Value =
        serde_json::from_str(&properties::mutate_results(&path, id, 7, 4, 8).unwrap()).unwrap();
    assert_eq!(mutation["observation"]["outcome"], "deferred");
    let source = std::fs::read_to_string(&path).unwrap();
    let spelling = bad["counterexample"]["arguments"][0]["value"]
        .as_str()
        .unwrap();
    let replay = source.replace(
        "fn main() -> i64\n{\n    0\n}",
        &format!("fn main() -> i64 {{ dropped({spelling}) }}"),
    );
    assert_ne!(source, replay);
    semaprax::check(&replay, Path::new("replay.spx")).unwrap();
}

#[test]
fn generated_bindings_cannot_hide_the_property_target() {
    let source = r#"module shadow;
@id("shadow.pair")
record Pair { @id("shadow.x") x: Option<i64>, @id("shadow.y") y: bool, }
@id("shadow.target")
fn target(p: Pair) -> i64 ensures result == 0 { 1 }
@id("shadow.direct")
fn direct(x: Option<bool>) -> bool ensures result { false }
@id("app.main")
fn main() -> i64 { 0 }
"#;
    let options = PropertyTestOptions::new(1, 4, 65536, 7).unwrap();
    for (name, direct) in [
        ("spx_present_0", "semaprax_property_present"),
        ("spx_field_0", "semaprax_property_payload"),
        ("spx_value_0", "spx_present_0"),
        ("input_field_0", "spx_value_0"),
    ] {
        let renamed = source
            .replace("fn target(", &format!("fn {name}("))
            .replace("fn direct(", &format!("fn {direct}("));
        let path = temp_source::write_temp(&renamed);
        let report = generate_value(&path, &options);
        for (function, id, expected) in [
            (name, "shadow.target", "Pair { x: None, y: false }"),
            (direct, "shadow.direct", "None"),
        ] {
            let item = function_entry(&report, function);
            assert_eq!(item["stable_id"], id);
            assert_eq!(item["counterexample"]["arguments"][0]["value"], expected);
        }
    }
}

#[test]
fn record_sampling_preserves_owned_text_and_defers_invariants() {
    let source = r#"module bounded;
@id("bounded.name")
record Name { @id("bounded.name.text") text: string, @id("bounded.name.on") on: bool, }
@id("bounded.seats")
record Seats { @id("bounded.seats.count") count: i64, }
    requires count >= 1
@id("bounded.check")
fn check_name(d: own Name) -> i64 ensures result != 0 {
    match own d { Name { text, on } => if on { 1 } else { string_len(text) }, }
}
@id("bounded.read")
fn read_seats(d: Seats) -> i64 { d.count }
@id("app.main")
fn main() -> i64 { 0 }
"#;
    let path = temp_source::write_temp(source);
    let options = PropertyTestOptions::new(1, 4, 65536, 7).unwrap();
    let report = generate_value(&path, &options);
    let check = function_entry(&report, "check_name");
    assert_eq!(
        check["counterexample"]["arguments"][0]["value"],
        r#"Name { text: "", on: false }"#
    );
    let read = function_entry(&report, "read_seats");
    assert_eq!(read["outcome"], "deferred");
    assert_eq!(read["reason"], "unsupported_parameter_type");
}

#[test]
fn guided_finite_copy_record_and_optional_bool_products() {
    let source = r#"module guided;
@id("guided.record")
record Inputs { @id("guided.first") first: Option<bool>, @id("guided.second") second: Option<bool>, @id("guided.flag") flag: bool, }
@id("guided.index")
fn index(v: Inputs) -> i64 {
    let a = match v.first { None => 0, Some(value) => if value { 2 } else { 1 }, };
    let b = match v.second { None => 0, Some(value) => if value { 2 } else { 1 }, };
    a * 6 + b * 2 + if v.flag { 1 } else { 0 }
}
@id("guided.early")
fn early(v: Inputs) -> i64 ensures result != 1 { index(v) }
@id("guided.last")
fn last(v: Inputs) -> i64 ensures result != 17 { index(v) }
@id("guided.good")
fn good(v: Inputs) -> i64 ensures result >= 0 && result <= 17 { index(v) }
@id("guided.option")
fn option(v: Option<bool>) -> i64 ensures result >= 0 {
    match v { None => 0, Some(value) => if value { 2 } else { 1 }, }
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    let path = temp_source::write_temp(source);
    let run = |id: &str, cases: usize| -> Value {
        serde_json::from_str(&properties::reduce_guided(&path, id, 7, cases, 8).unwrap()).unwrap()
    };
    let early = run("guided.early", 18);
    assert_eq!(early["mode"], "product");
    assert_eq!(early["total"], "18");
    assert_eq!(early["complete"], false);
    assert_eq!(early["domains"].as_array().unwrap().len(), 1);
    assert_eq!(early["domains"][0]["size"], "18");
    assert_eq!(
        early["domains"][0]["min"],
        "Inputs { first: None, second: None, flag: false }"
    );
    assert_eq!(
        early["domains"][0]["max"],
        "Inputs { first: Some(true), second: Some(true), flag: true }"
    );
    assert_eq!(early["observation"]["outcome"], "counterexample");
    assert_eq!(early["observation"]["case_index"], 1);
    assert_eq!(
        early["observation"]["original"]["arguments"],
        serde_json::json!([
            {"name":"v", "value":"Inputs { first: None, second: None, flag: true }"}
        ])
    );
    let last = run("guided.last", 18);
    assert_eq!(last["observation"]["outcome"], "counterexample");
    assert_eq!(last["observation"]["case_index"], 17);
    assert_eq!(last["complete"], true);
    assert_eq!(
        last["observation"]["original"]["arguments"],
        serde_json::json!([
            {"name":"v", "value":"Inputs { first: Some(true), second: Some(true), flag: true }"}
        ])
    );
    let good = run("guided.good", 18);
    assert_eq!(good["mode"], "product");
    assert_eq!(good["passed"], 18);
    assert_eq!(good["complete"], true);
    let short = run("guided.good", 17);
    assert_eq!(short["total"], "18");
    assert_eq!(short["passed"], 17);
    assert_eq!(short["complete"], false);
    let option = run("guided.option", 3);
    assert_eq!(option["mode"], "product");
    assert_eq!(option["total"], "3");
    assert_eq!(option["domains"][0]["size"], "3");
    assert_eq!(option["domains"][0]["min"], "None");
    assert_eq!(option["domains"][0]["max"], "Some(true)");
    assert_eq!(option["passed"], 3);
    assert_eq!(option["complete"], true);

    let strict = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg("properties")
        .arg(path.as_os_str())
        .args(["--guided", "guided.good", "--max-cases", "18", "--strict"])
        .output()
        .unwrap();
    assert_eq!(strict.status.code(), Some(0), "{strict:?}");
}
