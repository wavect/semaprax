//! `decreases` clauses: spelling, sampled comparison and report (#3013).
use super::*;

const MEASURES: &str = r#"
module test.measure;

@id("measure.down")
fn down(n: i64) -> i64
    requires 0 <= n && n <= 40
    decreases n
{
    if n == 0 { 0 } else { 1 + down(n - 1) }
}

@id("measure.fib")
fn fib(n: i64) -> i64
    requires 0 <= n && n <= 6
    decreases n
{
    if n < 2 { n } else { fib(n - 1) + fib(n - 2) }
}

@id("measure.even")
fn even(n: i64) -> bool
    requires 0 <= n && n <= 40
    decreases n
{
    if n == 0 { true } else { odd(n - 1) }
}

@id("measure.odd")
fn odd(n: i64) -> bool
    requires 0 <= n && n <= 40
    decreases n
{
    if n == 0 { false } else { even(n - 1) }
}

@id("measure.half")
fn half(n: usize) -> usize
    requires n <= 40usize
    decreases n as i64
{
    if n < 2usize { 0usize } else { half(n - 2usize) + 1usize }
}

@id("measure.grid")
fn grid(n: i64) -> i64
    requires 0 <= n && n <= 9
{
    let mut row = 0;
    let mut cells = 0;
    while row < n decreases n - row {
        let mut column = 0;
        while column < n decreases n - column {
            column = column + 1;
            cells = cells + 1;
        }
        row = row + 1;
    }
    cells
}

@id("measure.stuck")
fn stuck(n: i64) -> i64
    requires 0 <= n && n <= 40
    decreases n
{
    if n == 0 { 0 } else { stuck(n + 0 * n + 1 - 1) }
}

@id("measure.bounce")
fn bounce(n: i64) -> i64
    requires 0 <= n && n <= 40
    decreases n
{
    if n == 0 { 0 } else { 1 + hop(n) }
}

@id("measure.hop")
fn hop(n: i64) -> i64
{
    bounce(n)
}

@id("measure.slide")
fn slide(n: i64) -> i64
    requires -3 <= n && n <= 0
    decreases n
{
    if n == -3 { 0 } else { 1 + slide(n - 1) }
}

@id("measure.climb")
fn climb(n: i64) -> i64
    requires 0 <= n && n <= 40
{
    let mut i = 0;
    while i != n decreases i {
        i = i + 1;
    }
    i
}

@id("measure.checked")
fn checked(n: i64) -> Result<i64, i64>
    requires 0 <= n && n <= 40
    decreases n
{
    if n == 0 { Ok(0) } else { checked(n) }
}

@id("app.main")
fn main() -> i64
{
    down(5) + grid(3)
}
"#;

#[test]
fn a_measure_that_decreases_is_silent() {
    let path = temp_source::write_temp(MEASURES);
    let report = generate_value(&path, &PropertyTestOptions::default());
    for name in ["down", "fib", "even", "odd", "half", "grid"] {
        let entry = function_entry(&report, name);
        assert_eq!(entry["outcome"], "analyzed", "{entry}");
        assert_eq!(entry["discharged_cases"], 64, "{entry}");
        assert!(entry.get("measure_failure").is_none(), "{entry}");
    }
}

/// The failure names the clause, the repeating call and both values.
#[test]
fn a_measure_that_does_not_decrease_is_reported_with_its_call() {
    let path = temp_source::write_temp(MEASURES);
    let report = generate_value(&path, &PropertyTestOptions::default());
    let line = |text: &str| {
        let found = MEASURES.lines().position(|line| line.contains(text));
        found.unwrap() as u64 + 1
    };
    for (name, call, value, before, after) in [
        ("stuck", "stuck(n + 0 * n + 1 - 1)", "1", "1", "1"),
        ("bounce", "bounce(n)", "1", "1", "1"),
        ("slide", "slide(n - 1)", "0", "-1", "-2"),
        ("checked", "checked(n)", "1", "1", "1"),
    ] {
        let entry = function_entry(&report, name);
        let failure = &entry["measure_failure"];
        assert_eq!(failure["decreases"], "n", "{entry}");
        assert_eq!(failure["call"]["text"], call, "{entry}");
        assert_eq!(failure["before"], before, "{entry}");
        assert_eq!(failure["after"], after, "{entry}");
        assert_eq!(failure["arguments"][0]["value"], value, "{entry}");
        let reasons = entry["runtime_reasons"].as_array().unwrap();
        assert!(reasons
            .iter()
            .any(|reason| reason == "measure_not_decreasing"));
    }
    let stuck = &function_entry(&report, "stuck")["measure_failure"];
    assert_eq!(stuck["call"]["line"], line("else { stuck("));
    // `hop` has no clause: the call of `bounce` in it is the one that repeats.
    let bounce = &function_entry(&report, "bounce")["measure_failure"];
    assert_eq!(bounce["call"]["line"], line("    bounce(n)"));

    let climb = &function_entry(&report, "climb")["measure_failure"];
    assert_eq!(climb["decreases"], "i");
    assert_eq!(climb["line"], line("while i != n"));
    assert!(climb["call"].is_null(), "{climb}");
    assert_eq!(
        (&climb["before"], &climb["after"]),
        (&"0".into(), &"1".into())
    );

    let failures = properties::strict_failures(&report.to_string());
    let wanted = "`stuck` has a case with measure_not_decreasing";
    assert!(
        failures.iter().any(|failure| failure == wanted),
        "{failures:?}"
    );
    assert!(!failures.iter().any(|failure| failure.contains("`down`")));
}

/// The clause stays a clause through `fmt`, comments included, and both
/// engines run the program.
#[test]
fn a_measure_is_written_once_and_runs() {
    let written = r#"module test.measure;

// first
@id("measure.sum")
fn sum(n: i64) -> i64
    decreases n
    requires n >= 0
{ // start
    let mut i = 0;
    while i < n decreases n - i { // next
        i += 1;
    }
    if n == 0 { 0 } else { i + sum(n - 1) }
}

@id("app.main")
fn main() -> i64 { let decreases = sum(3); decreases }
"#;
    let path = temp_source::write_temp(written);
    let run = |arguments: &[&str]| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_semaprax"));
        let output = command
            .arg(arguments[0])
            .arg(path.as_os_str())
            .args(&arguments[1..]);
        output.output().unwrap()
    };
    let output = run(&["run"]);
    assert_eq!(output.stdout, b"6\n", "{output:?}");
    assert!(run(&["fmt"]).status.success());
    let formatted = std::fs::read_to_string(&path).unwrap();
    assert!(formatted.contains("    requires n >= 0\n    decreases n\n{\n    // start\n"));
    assert!(formatted.contains("    while i < n decreases n - i {\n        // next\n"));
    assert!(!formatted.contains("_if"), "{formatted}");
    assert!(run(&["fmt", "--check"]).status.success());
    assert_eq!(run(&["run"]).stdout, b"6\n");
}

#[test]
fn a_measure_is_one_i64() {
    for (clauses, code) in [
        ("decreases n decreases n", "SPX-P106"),
        ("decreases n == 0", "SPX-T232"),
    ] {
        let source = format!(
            "module test.measure;\n@id(\"app.main\") fn main() -> i64 {{ f(1) }}\n@id(\"f\") fn f(n: i64) -> i64 {clauses} {{ n }}\n"
        );
        let path = temp_source::write_temp(&source);
        let errors = properties::generate(&path, &PropertyTestOptions::default()).unwrap_err();
        assert_eq!(errors[0].code, code, "{errors:?}");
    }
}

/// A law has no measure of its own and fails with one of its callees.
#[test]
fn a_law_checks_the_measures_below_it() {
    let source = "module test.measure;\n@id(\"f\") fn f(n: i64) -> i64 decreases n { if n == 0 { 0 } else { f(n) } }\n@id(\"l\") law l(n: i64) requires 0 <= n && n <= 3 { f(n) == 0 }\n@id(\"app.main\") fn main() -> i64 { 0 }\n";
    let program = semaprax::parse(source, Path::new("law.spx")).unwrap();
    let samples = properties::sample_laws(&program, &[]);
    let failure = samples[0].failure().unwrap();
    assert!(failure.contains("did not decrease"), "{failure}");

    let own = source.replace("n <= 3 {", "n <= 3 decreases n {");
    let refused = semaprax::parse(&own, Path::new("law.spx")).unwrap_err();
    assert_eq!(refused.code, "SPX-P104");
}
