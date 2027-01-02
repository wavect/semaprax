//! What a law shows at its constants: a stop at run time (#4241) and the
//! constants of `usize` and `u8` inputs (#4242).
use super::*;

/// Each function is wrong at one value that a comparison names. A law over
/// an interval of a million values seldom draws it.
///
/// `capped` takes a `usize`, so the reference interpreter evaluates its law
/// and checks the `ensures` of the callee. The scalar evaluator, which takes
/// laws over `i64` alone, checks no `ensures` of a callee for any input.
const STOPS: &str = r#"module stops;

@id("stops.ratio")
fn ratio(total: i64) -> i64
{
    if total == 5003 {
        total / (total - 5003)
    } else {
        total
    }
}

@id("stops.capped")
fn capped(total: usize) -> usize
    ensures result <= total
{
    if total == 7001usize {
        total + 1usize
    } else {
        total
    }
}

@id("app.main")
fn main() -> i64
{
    0
}

@id("stops.law.ratio")
law ratio_keeps(total: i64)
    requires total >= 0 && total <= 1000000
{
    ratio(total) == total
}

@id("stops.law.safe")
law ratio_safe(total: i64)
    requires total >= 0 && total <= 1000
{
    ratio(total) == total
}

@id("stops.law.capped")
law capped_keeps(total: usize)
    requires total <= 1000000usize
{
    capped(total) >= 0usize
}
"#;

fn run(command: &str, path: &Path, arguments: &[&str]) -> (Option<i32>, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .arg(command)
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

fn law<'a>(report: &'a Value, stable_id: &str) -> &'a Value {
    report["laws"]
        .as_array()
        .unwrap()
        .iter()
        .find(|law| law["stable_id"] == stable_id)
        .unwrap_or_else(|| panic!("{stable_id}: {report}"))
}

#[test]
fn a_stop_at_a_constant_is_reported_and_a_rejected_one_is_filtered() {
    let path = temp_source::write_temp(STOPS);
    let options = PropertyTestOptions::default();
    let text = properties::generate(&path, &options).unwrap();
    // The same seed gives the same report.
    assert_eq!(text, properties::generate(&path, &options).unwrap());
    let report: Value = serde_json::from_str(&text).unwrap();

    // No seeded sample is 5003. Of -1, 0, 1, 5002, 5003, 5004, 999999,
    // 1000000 and 1000001 the guard rejects two and 5003 divides by zero.
    let stopped = function_entry(&report, "ratio_keeps");
    assert_eq!(stopped["cases_attempted"], 64, "{stopped}");
    assert_eq!(stopped["discharged_cases"], 64, "{stopped}");
    assert_eq!(stopped["runtime_failures"], 0, "{stopped}");
    assert_eq!(
        stopped["runtime_reasons"],
        serde_json::json!(["division_by_zero"])
    );
    assert!(stopped["counterexample"].is_null(), "{stopped}");
    assert_eq!(stopped["boundary_cases"], 9, "{stopped}");
    assert_eq!(stopped["boundary_held"], 6, "{stopped}");
    assert_eq!(stopped["boundary_runtime_failures"], 1, "{stopped}");

    // The guard of the true law rejects 5003 with its neighbours: that is a
    // filtered input and no stop.
    let safe = function_entry(&report, "ratio_safe");
    assert_eq!(safe["runtime_failures"], 0, "{safe}");
    assert_eq!(safe["runtime_reasons"], serde_json::json!([]));
    assert_eq!(safe["boundary_cases"], 9, "{safe}");
    assert_eq!(safe["boundary_held"], 4, "{safe}");
    assert!(safe.get("boundary_runtime_failures").is_none(), "{safe}");

    // Of 0, 1, 7000, 7001, 7002, 999999, 1000000 and 1000001 the guard
    // rejects the last and 7001 breaks the `ensures` of the callee, although
    // the proposition is true for the value that it computes.
    let broken = function_entry(&report, "capped_keeps");
    assert_eq!(broken["discharged_cases"], 64, "{broken}");
    assert_eq!(broken["runtime_failures"], 0, "{broken}");
    assert!(broken["counterexample"].is_null(), "{broken}");
    assert_eq!(broken["boundary_cases"], 8, "{broken}");
    assert_eq!(broken["boundary_held"], 6, "{broken}");
    assert_eq!(
        broken["runtime_reasons"],
        serde_json::json!(["callee_ensures_violated"])
    );
    assert_eq!(broken["boundary_runtime_failures"], 1, "{broken}");

    // `--strict` judges the stop as it judges a seeded one.
    let strict = properties::strict_failures(&text);
    let about = |name: &str| -> Vec<&String> {
        let name = format!("`{name}`");
        strict.iter().filter(|line| line.contains(&name)).collect()
    };
    let lines = about("ratio_keeps");
    assert!(
        lines
            .iter()
            .any(|line| line
                .contains("stops for an input that meets its `requires` (division_by_zero)")),
        "{strict:?}"
    );
    assert!(about("ratio_safe").is_empty(), "{strict:?}");

    let (code, stdout, stderr) = run("properties", &path, &[]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(
        stdout.contains("\"boundary_runtime_failures\":1"),
        "{stdout}"
    );
    let (code, strict_stdout, stderr) = run("properties", &path, &["--strict"]);
    assert_eq!(code, Some(1), "{stderr}");
    assert_eq!(strict_stdout, stdout);
    assert!(
        stderr.contains("`ratio_keeps` stops for an input that meets its `requires`"),
        "{stderr}"
    );

    let (_, brief, _) = run("properties", &path, &["--brief"]);
    let brief: Value = serde_json::from_str(&brief).unwrap();
    let kept = brief["functions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["stable_id"] == "stops.law.ratio")
        .unwrap();
    assert_eq!(kept["boundary_runtime_failures"], 1, "{kept}");
}

#[test]
fn test_counts_a_stop_at_a_constant_and_fails_a_broken_callee() {
    let path = temp_source::write_temp(STOPS);
    let (code, stdout, stderr) = run("test", &path, &[]);
    // An overflow or a division by zero is no counterexample; the line of
    // the law counts it. A callee that broke its `ensures` fails the law.
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    let line = |id: &str| {
        let start = format!("law {id} ");
        stdout
            .lines()
            .find(|line| line.starts_with(&start))
            .unwrap_or_else(|| panic!("{id}: {stdout}{stderr}"))
    };
    assert!(
        line("stops.law.ratio")
            .ends_with("; 1 input at its constants failed at run time (division_by_zero)"),
        "{stdout}"
    );
    assert!(line("stops.law.ratio").contains("held on 64 samples and 6 inputs at its constants"));
    assert!(
        !line("stops.law.safe").contains("failed at run time"),
        "{stdout}"
    );
    assert!(
        stderr.contains(
            "failed stops.law.capped: a function called by `capped(total) >= 0usize` broke its own `ensures`"
        ),
        "{stderr}"
    );
    assert!(stderr.ends_with("laws failed: 1 of 3\n"), "{stderr}");

    let (code, stdout, _) = run("test", &path, &["--json"]);
    assert_eq!(code, Some(1));
    let report: Value = serde_json::from_str(&stdout).unwrap();
    let stopped = law(&report, "stops.law.ratio");
    assert_eq!(stopped["passed"], true, "{stopped}");
    assert_ne!(stopped["decision"], "refuted", "{stopped}");
    assert_eq!(stopped["runtime_failures"], 0, "{stopped}");
    assert_eq!(stopped["runtime_failures_at_constants"], 1, "{stopped}");
    assert_eq!(
        stopped["runtime_reasons"],
        serde_json::json!(["division_by_zero"])
    );
    let safe = law(&report, "stops.law.safe");
    assert_eq!(safe["passed"], true, "{safe}");
    assert!(
        safe.get("runtime_failures_at_constants").is_none(),
        "{safe}"
    );
    let broken = law(&report, "stops.law.capped");
    assert_eq!(broken["passed"], false, "{broken}");
    assert_eq!(broken["decision"], "not_evaluated", "{broken}");
    assert_eq!(broken["runtime_failures_at_constants"], 1, "{broken}");
}

/// The neighbour above the largest `i64` is a value that only a `usize`
/// holds. A law over signed inputs keeps no room for it: the limit is 96
/// values, and the first literal here has two.
#[test]
fn the_neighbour_above_the_largest_i64_takes_no_room_from_a_signed_law() {
    let excluded: String = (0..32)
        .map(|index| format!(" && n != {}", 1000 + 10 * index))
        .collect();
    let source = format!(
        r#"module widest;

@id("app.main")
fn main() -> i64
{{
    0
}}

@id("widest.law.same")
law same(n: i64)
    requires n <= 9223372036854775807{excluded}
{{
    n == n
}}
"#
    );
    let path = temp_source::write_temp(&source);
    let options = PropertyTestOptions::default();
    let text = properties::generate(&path, &options).unwrap();
    assert_eq!(text, properties::generate(&path, &options).unwrap());
    let report: Value = serde_json::from_str(&text).unwrap();
    let entry = function_entry(&report, "same");
    assert!(entry["counterexample"].is_null(), "{entry}");
    // Two values of the first literal and three of each of the other 32:
    // after 32 literals there are 95 values, so the last one is read too.
    // With the neighbour counted there would be 96, the last literal would
    // be left out and 95 inputs would remain. The guard rejects 32.
    assert_eq!(entry["boundary_cases"], 98, "{entry}");
    assert_eq!(entry["boundary_held"], 66, "{entry}");
    assert!(entry.get("boundary_runtime_failures").is_none(), "{entry}");
    assert_eq!(entry["runtime_reasons"], serde_json::json!([]), "{entry}");
}

/// The measure stays the same for 4321 only.
const STUCK: &str = r#"module stuck;

@id("stuck.settle")
fn settle(n: i64) -> i64
    requires 0 <= n && n <= 100000
    decreases n
{
    if n == 4321 {
        settle(n)
    } else {
        0
    }
}

@id("app.main")
fn main() -> i64
{
    0
}

@id("stuck.law.ends")
law settle_ends(n: i64)
    requires 0 <= n && n <= 100000
{
    settle(n) == 0
}
"#;

#[test]
fn a_measure_that_stays_the_same_at_a_constant_is_shown_and_fails_the_law() {
    let path = temp_source::write_temp(STUCK);
    let text = properties::generate(&path, &PropertyTestOptions::default()).unwrap();
    let report: Value = serde_json::from_str(&text).unwrap();
    let entry = function_entry(&report, "settle_ends");
    assert_eq!(entry["runtime_failures"], 0, "{entry}");
    assert_eq!(entry["boundary_runtime_failures"], 1, "{entry}");
    assert_eq!(
        entry["runtime_reasons"],
        serde_json::json!(["measure_not_decreasing"])
    );
    let measure = &entry["measure_failure"];
    assert_eq!(measure["decreases"], "n", "{entry}");
    assert_eq!(measure["before"], "4321", "{entry}");
    assert_eq!(measure["after"], "4321", "{entry}");
    assert_eq!(measure["arguments"][0]["value"], "4321", "{entry}");
    let strict = properties::strict_failures(&text);
    assert!(
        strict
            .iter()
            .any(|line| line.contains("`settle_ends`") && line.contains("measure_not_decreasing")),
        "{strict:?}"
    );

    let (code, _, stderr) = run("test", &path, &[]);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(
        stderr.contains(
            "failed stuck.law.ends: a `decreases` measure below `settle(n) == 0` did not decrease"
        ),
        "{stderr}"
    );
}

/// #4242: three lengths and one byte are wrong. The seven fixed inputs of a
/// `usize` or a `u8` are the only seeded ones here, and none is among them.
const UNSIGNED: &str = r#"module sizes;

@id("sizes.window")
fn window(length: usize) -> usize
{
    if length >= 5000usize && length < 5003usize {
        0usize
    } else {
        length
    }
}

@id("sizes.mark")
fn mark(byte: u8) -> u8
{
    if byte == 200u8 {
        0u8
    } else {
        byte
    }
}

@id("app.main")
fn main() -> i64
{
    0
}

@id("sizes.law.window")
law window_keeps(length: usize)
    requires length <= 1000000usize
{
    window(length) == length
}

@id("sizes.law.mark")
law mark_keeps(byte: u8)
{
    mark(byte) == byte
}

@id("sizes.law.size_low")
law size_low(length: usize)
{
    length >= 0usize
}

@id("sizes.law.size_high")
law size_high(length: usize)
{
    length <= 18446744073709551615usize
}

@id("sizes.law.byte_low")
law byte_low(byte: u8)
{
    byte >= 0u8
}

@id("sizes.law.byte_high")
law byte_high(byte: u8)
{
    byte <= 255u8
}

@id("sizes.law.mixed")
law mixed(a: i64, n: usize)
    requires -5 <= a && a <= 5
{
    a * 1 == a && n / 1usize == n
}
"#;

#[test]
fn unsigned_inputs_are_sampled_at_constants_inside_their_range() {
    let path = temp_source::write_temp(UNSIGNED);
    let options = PropertyTestOptions::new(7, 64, 65536, 7).unwrap();
    let text = properties::generate(&path, &options).unwrap();
    assert_eq!(text, properties::generate(&path, &options).unwrap());
    let report: Value = serde_json::from_str(&text).unwrap();
    let argument = |name: &str| {
        let entry = function_entry(&report, name);
        assert_eq!(entry["cases_attempted"], 7, "{entry}");
        assert_eq!(entry["runtime_failures"], 0, "{entry}");
        entry["counterexample"]["arguments"][0]["value"]
            .as_str()
            .unwrap_or_else(|| panic!("{entry}"))
            .to_owned()
    };

    let length = argument("window_keeps");
    let length: u64 = length.trim_end_matches("usize").parse().unwrap();
    assert!((5000..5003).contains(&length), "{length}");
    assert_eq!(argument("mark_keeps"), "200u8");

    // The neighbour below zero and the one above the largest value are left
    // out. A wrapped one would be a third input.
    for name in ["size_low", "size_high", "byte_low", "byte_high"] {
        let entry = function_entry(&report, name);
        assert!(entry["counterexample"].is_null(), "{entry}");
        assert_eq!(entry["discharged_cases"], 7, "{entry}");
        assert_eq!(entry["boundary_cases"], 2, "{entry}");
        assert_eq!(entry["boundary_held"], 2, "{entry}");
    }

    // -6, -5, -4, 4, 5 and 6: `a` takes all six and the guard rejects two.
    // `n` takes the three that a size holds, alone and then with `a`, where
    // the guard rejects 6.
    let mixed = function_entry(&report, "mixed");
    assert!(mixed["counterexample"].is_null(), "{mixed}");
    assert_eq!(mixed["boundary_cases"], 12, "{mixed}");
    assert_eq!(mixed["boundary_held"], 9, "{mixed}");
    assert!(properties::strict_failures(&text)
        .iter()
        .all(|line| !line.contains("`mixed`") && !line.contains("_low`")));

    let (code, _, stderr) = run("properties", &path, &["--max-cases", "7", "--strict"]);
    assert_eq!(code, Some(1), "{stderr}");
    assert!(
        stderr.contains("`window_keeps` has a counterexample")
            && stderr.contains("`mark_keeps` has a counterexample"),
        "{stderr}"
    );
}
