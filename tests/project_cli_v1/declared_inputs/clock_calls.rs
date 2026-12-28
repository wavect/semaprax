//! Fixed time is data. The trace preserves only the reads that ran.
use super::*;

const CLOCK_CALLS: &str = r#"module trace;
permit { clock.read, process.args.read, process.stdout.write }
@id("trace.main") fn main() -> i64 { 0 }
@id("trace.test_reads")
@given_clock("1700000000123")
@given_args()
@expect_called("clock_read")
@expect_followed_by("args_len", "clock_read")
@expect_followed_by("clock_read", "stdout_write")
@expect_call_count("clock_read", "2")
fn test_reads() -> i64 uses { clock.read, process.args.read, process.stdout.write }
{
    let first = clock_read();
    let same = args_len() == 0usize && clock_read() == first;
    println("done");
    if same { 0 } else { 1 }
}
"#;

#[test]
fn declared_clock_calls_count_only_evaluated_reads_in_order() {
    let fixture = temp_dir::TempDir::new_canonical("clock-calls");
    let ast = semaprax::check(CLOCK_CALLS, "case.spx").unwrap();
    let canonical = semaprax::format::canonical(&ast);
    assert!(canonical.contains(r#"@expect_call_count("clock_read", "2")"#));
    let again = semaprax::check(&canonical, "case.spx").unwrap();
    assert_eq!(semaprax::format::canonical(&again), canonical);
    assert_eq!(
        semaprax::graph::to_json(&ast).unwrap(),
        semaprax::graph::to_json(&again).unwrap()
    );
    let (code, report, shown) = run(&fixture, &canonical, &[]);
    assert_eq!(code, Some(0), "{shown}");
    assert_eq!(
        report["tests"][0]["calls"],
        serde_json::json!(["clock_read", "args_len", "clock_read", "stdout_write"])
    );
    for (from, to, why) in [
        (
            r#""2""#,
            r#""1""#,
            "`clock_read` was called 2 times, expected 1",
        ),
        (
            r#""clock_read", "stdout_write""#,
            r#""clock_read", "args_len""#,
            "`clock_read` was not followed by `args_len`",
        ),
    ] {
        let (code, report, shown) = run(&fixture, &CLOCK_CALLS.replace(from, to), &[]);
        assert_eq!(code, Some(1), "{shown}");
        assert!(
            report["tests"][0]["failure"]
                .as_str()
                .unwrap()
                .contains(why),
            "{shown}"
        );
    }
    let skipped = CLOCK_CALLS
        .replace("let first = clock_read();", "let first = 0;")
        .replace("== 0usize &&", "== 0usize ||")
        .replace("@expect_called", "@expect_not_called")
        .replace(r#"@expect_followed_by("args_len", "clock_read")"#, "")
        .replace(r#"@expect_followed_by("clock_read", "stdout_write")"#, "")
        .replace(r#""2""#, r#""0""#);
    let (code, report, shown) = run(&fixture, &skipped, &[]);
    assert_eq!(code, Some(0), "{shown}");
    assert_eq!(
        report["tests"][0]["calls"],
        serde_json::json!(["args_len", "stdout_write"])
    );
    for target in ["native", "wasm"] {
        let (code, _, shown) = run(&fixture, CLOCK_CALLS, &["--target", target]);
        assert_eq!(code, Some(1), "{shown}");
        assert!(
            shown.contains("SPX-F118") && shown.contains("expects host calls"),
            "{shown}"
        );
    }
}

#[test]
fn declared_clock_calls_require_an_unqualified_name_effect_and_time() {
    for (source, reason) in [
        (
            CLOCK_CALLS.replace(r#""clock_read""#, r#""clock_read a""#),
            "only a file operation takes a path",
        ),
        (
            CLOCK_CALLS.replace(r#""clock_read""#, r#""clock_read=empty""#),
            "invalid answer selector",
        ),
        (
            CLOCK_CALLS.replace(r#""clock_read""#, r#""clock_read=nonempty""#),
            "invalid answer selector",
        ),
        (
            CLOCK_CALLS.replace(r#"@given_clock("1700000000123")"#, ""),
            "declares no `@given_clock`",
        ),
        (
            CLOCK_CALLS.replace("1700000000123", "253402300800000"),
            "must be between 0 and 253402300799999",
        ),
        (
            calls(r#"@expect_not_called("clock_read")"#),
            "`clock_read` needs `clock.read`",
        ),
    ] {
        let error = semaprax::parse(&source, "case.spx").unwrap_err();
        assert_eq!(error.code, "SPX-P131");
        assert!(error.message.contains(reason), "{error:?}");
    }
}

#[test]
fn declared_clock_calls_generate_a_replayable_count_witness() {
    let fixture = temp_dir::TempDir::new_canonical("clock-witness");
    let before = r#"module audit;
permit { clock.read }
@id("audit.main") fn main() -> i64 { 0 }
@id("audit.test_reads") @given_clock("123")
fn test_reads() -> i64 uses { clock.read } { clock_read() - clock_read() }
"#;
    let after = before.replace(" - clock_read()", " - 123");
    for source in [before, &after] {
        assert_eq!(run(&fixture, source, &[]).0, Some(0));
    }
    std::fs::write(fixture.join("before.spx"), before).unwrap();
    std::fs::write(fixture.join("after.spx"), &after).unwrap();
    let output = cli(
        &fixture,
        &[
            "test",
            "before.spx",
            "--against",
            "after.spx",
            "--as-test",
            "audit.test_reads",
        ],
    );
    assert!(output.status.success(), "{}", stderr(&output));
    let case = stdout(&output);
    assert!(case.contains(r#"@given_clock("123")"#), "{case}");
    assert!(
        case.contains(r#"@expect_call_count("clock_read", "2")"#),
        "{case}"
    );
    for (source, expected) in [(before, 0), (after.as_str(), 1)] {
        let (code, _, shown) = run(&fixture, &format!("{source}\n{case}"), &[]);
        assert_eq!(code, Some(expected), "{shown}");
    }
}
