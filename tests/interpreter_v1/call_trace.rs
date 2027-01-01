//! `semaprax run --call-trace N` (`docs/INTERPRETER-V1.md`).
use super::{cli, domain_digest, write_temp, SOURCE_DIGEST_DOMAIN};
use serde_json::Value;

const HELPERS: &str = r#"module calls;
@id("app.positive")
fn positive(n: i64) -> bool { n > 0 }
@id("app.leaf")
fn leaf(n: i64) -> i64 requires positive(n) { n + 1 }
@id("app.twice")
fn twice(n: i64) -> i64 { leaf(n) + leaf(n) }
@id("app.no")
fn no() -> bool { false }
@id("app.count")
fn count(n: i64, acc: i64) -> i64 { if n == 0 { acc } else { count(n - 1, acc + 1) } }
@id("app.deep")
fn deep(n: i64) -> i64 { if n == 0 { 0 } else { 1 + deep(n - 1) } }
"#;

fn with_main(body: &str) -> String {
    format!("{HELPERS}@id(\"app.main\")\nfn main() -> i64 {{ {body} }}\n")
}

/// Run `source` with and without a trace of `limit` events, in text and in
/// JSON, and return the trace after checking that nothing else differs.
fn traced(source: &str, limit: usize, options: &[&str]) -> Value {
    let path = write_temp(source);
    let file = path.to_str().unwrap();
    let limit = limit.to_string();
    let mut traces = Vec::new();
    for json in [&[][..], &["--json"][..]] {
        let plain_args = [&["run", file][..], json, options].concat();
        let plain = cli(&plain_args);
        let args = [&plain_args[..], &["--call-trace", limit.as_str()]].concat();
        let observed = cli(&args);
        assert_eq!((observed.0, &observed.1), (plain.0, &plain.1));
        let trace = observed
            .2
            .strip_prefix(&plain.2)
            .unwrap_or_else(|| panic!("{observed:?}\n{plain:?}"));
        assert!(!plain.2.contains("semaprax.call-trace"));
        assert_eq!(trace.matches('\n').count(), 1, "{trace}");
        assert!(trace.ends_with('\n') && trace.is_ascii());
        assert_eq!(cli(&args), observed);
        traces.push(trace.to_owned());
    }
    assert_eq!(traces[0], traces[1]);
    let trace: Value = serde_json::from_str(&traces[0]).unwrap();
    assert_eq!(trace["schema"], "semaprax.call-trace.v1");
    assert_eq!(
        trace["source"],
        domain_digest(SOURCE_DIGEST_DOMAIN, source.as_bytes())
    );
    trace
}

/// Each event as `event call depth function`.
fn events(trace: &Value) -> Vec<String> {
    let rows = trace["events"].as_array().unwrap();
    rows.iter()
        .map(|row| {
            format!(
                "{} {} {} {}",
                row["event"].as_str().unwrap(),
                row["call"],
                row["depth"],
                row["function"].as_str().unwrap()
            )
        })
        .collect()
}

#[test]
fn call_trace_orders_nested_repeated_and_contract_calls() {
    let trace = traced(&with_main("twice(987654321)"), 4096, &[]);
    assert_eq!(
        events(&trace),
        [
            "enter 1 0 app.main",
            "enter 2 1 app.twice",
            "enter 3 2 app.leaf",
            "enter 4 3 app.positive",
            "return 4 3 app.positive",
            "return 3 2 app.leaf",
            "enter 5 2 app.leaf",
            "enter 6 3 app.positive",
            "return 6 3 app.positive",
            "return 5 2 app.leaf",
            "return 2 1 app.twice",
            "return 1 0 app.main",
        ]
    );
    assert_eq!(trace["omitted"], 0);
    // No argument or result, also not the sum or the incremented argument.
    let text = trace.to_string();
    for value in ["987654321", "987654322", "1975308644"] {
        assert!(!text.contains(value), "{text}");
    }
}

#[test]
fn call_trace_separates_runs_with_equal_call_counts() {
    let profile = |body: &str| {
        let path = write_temp(&with_main(body));
        let (code, _, rows) = cli(&["run", path.to_str().unwrap(), "--step-profile", "9"]);
        assert_eq!(code, 0);
        rows
    };
    let (left, right) = ("leaf(2) + deep(0)", "deep(0) + leaf(2)");
    assert_eq!(profile(left), profile(right));
    let order = |body: &str| events(&traced(&with_main(body), 64, &[]));
    let (left, right) = (order(left), order(right));
    assert_eq!(left.len(), right.len());
    assert_eq!(left[1], "enter 2 1 app.leaf");
    assert_eq!(right[1], "enter 2 1 app.deep");
}

#[test]
fn call_trace_omits_calls_that_short_circuiting_skips() {
    let trace = traced(
        &with_main("if no() && positive(1) { 1 } else { 2 }"),
        64,
        &[],
    );
    assert_eq!(
        events(&trace),
        [
            "enter 1 0 app.main",
            "enter 2 1 app.no",
            "return 2 1 app.no",
            "return 1 0 app.main",
        ]
    );
}

#[test]
fn call_trace_marks_self_tail_calls_and_nests_other_recursion() {
    assert_eq!(
        events(&traced(&with_main("count(2, 0)"), 64, &[])),
        [
            "enter 1 0 app.main",
            "enter 2 1 app.count",
            "tail_call 2 1 app.count",
            "tail_call 2 1 app.count",
            "return 2 1 app.count",
            "return 1 0 app.main",
        ]
    );
    assert_eq!(
        events(&traced(&with_main("deep(2)"), 64, &[])),
        [
            "enter 1 0 app.main",
            "enter 2 1 app.deep",
            "enter 3 2 app.deep",
            "enter 4 3 app.deep",
            "return 4 3 app.deep",
            "return 3 2 app.deep",
            "return 2 1 app.deep",
            "return 1 0 app.main",
        ]
    );
}

#[test]
fn call_trace_keeps_the_first_failure_and_its_callers() {
    let trace = traced(&with_main("twice(0 - 7) + deep(1)"), 64, &[]);
    assert_eq!(
        events(&trace),
        [
            "enter 1 0 app.main",
            "enter 2 1 app.twice",
            "enter 3 2 app.leaf",
            "enter 4 3 app.positive",
            "return 4 3 app.positive",
            "fail 3 2 app.leaf",
            "fail 2 1 app.twice",
            "fail 1 0 app.main",
        ]
    );
    for failed in &trace["events"].as_array().unwrap()[5..] {
        assert_eq!(failed["reason"], "language_failure");
        assert_eq!(failed["domain_id"], "semaprax.contract.v1");
        assert_eq!(failed["code"], 1);
    }
}

#[test]
fn call_trace_reports_both_capacity_limits() {
    let source = with_main("twice(1)");
    let path = write_temp(&source);
    let (_, envelope, _) = cli(&["run", path.to_str().unwrap(), "--json"]);
    let envelope: Value = serde_json::from_str(&envelope).unwrap();
    let steps = envelope["payload"]["fuel"]["steps_used"].as_u64().unwrap();

    let whole = traced(&source, 64, &["--max-steps", &steps.to_string()]);
    assert_eq!(whole["events"][11]["event"], "return");
    let short = traced(&source, 64, &["--max-steps", &(steps - 1).to_string()]);
    let last = short["events"].as_array().unwrap().last().unwrap();
    assert_eq!(last["event"], "fail");
    assert_eq!(last["call"], 1);
    assert_eq!(last["reason"], "fuel_exhausted");

    // The refused 257th frame never started.
    let deep = traced(&with_main("deep(300)"), 4096, &[]);
    let rows = deep["events"].as_array().unwrap();
    assert_eq!(rows.len(), 512);
    assert_eq!(rows[255]["event"], "enter");
    assert_eq!(rows[255]["depth"], 255);
    assert_eq!(rows[256]["event"], "fail");
    assert_eq!(rows[256]["call"], 256);
    assert_eq!(rows[256]["reason"], "call_depth_exceeded");
}

#[test]
fn call_trace_keeps_a_prefix_and_counts_the_rest() {
    let source = with_main("twice(1)");
    let all = traced(&source, 12, &[]);
    assert_eq!((events(&all).len(), &all["omitted"]), (12, &Value::from(0)));
    assert_eq!(all["limits"]["events"], 12);
    for limit in [1, 11] {
        let part = traced(&source, limit, &[]);
        assert_eq!(events(&part), events(&all)[..limit]);
        assert_eq!(part["omitted"], 12 - limit);
    }

    // The byte limit of the line ends a long trace before 4096 events do.
    let name = format!("app.{}", "x".repeat(200));
    let long = source.replace("app.positive", &name).replace(
        "twice(1)",
        "let mut n = 0; while n < 1000 { n = leaf(n + 1) - 1; } n",
    );
    let trace = traced(&long, 4096, &[]);
    let kept = events(&trace).len();
    assert!(kept < 4002, "{kept}");
    assert_eq!(trace["omitted"], 4002 - kept);
    assert!(trace.to_string().len() < 262_144);
}

#[test]
fn call_trace_has_its_own_line_after_program_output() {
    let path = write_temp(
        "module tool;\npermit { process.args.read, process.stderr.write }\n@id(\"app.main\")\nfn main() -> i64\n    uses { process.stderr.write }\n{ eprint(\"open\"); 7 }\n",
    );
    let file = path.to_str().unwrap();
    let plain = cli(&["run", file, "--", "private-argument"]);
    assert_eq!((plain.0, plain.2.as_str()), (7, "open"), "{plain:?}");
    let observed = cli(&["run", file, "--call-trace", "9", "--", "private-argument"]);
    assert_eq!((observed.0, &observed.1), (7, &plain.1));
    let trace = observed.2.strip_prefix("open\n").unwrap();
    assert!(!trace.contains("private-argument"));
    let trace: Value = serde_json::from_str(trace).unwrap();
    assert_eq!(
        events(&trace),
        ["enter 1 0 app.main", "return 1 0 app.main"]
    );
}

#[test]
fn call_trace_refuses_other_routes_and_programs_that_never_start() {
    let path = write_temp(&with_main("leaf(1)"));
    let file = path.to_str().unwrap();
    for arguments in [
        &["run", file, "--call-trace", "0"][..],
        &["run", file, "--call-trace", "4097"],
        &["run", file, "--call-trace", "9", "--native"],
        &["run", file, "--call-trace", "9", "--step-profile", "9"],
        &["run", "examples/calculator-project", "--call-trace", "9"],
        &["test", file, "--call-trace", "9"],
    ] {
        let (code, stdout, stderr) = cli(arguments);
        assert_eq!((code, stdout.as_str()), (2, ""), "{arguments:?}");
        assert!(stderr.contains("--call-trace"), "{stderr}");
        assert!(!stderr.contains("semaprax.call-trace"), "{stderr}");
    }

    let invalid = write_temp(&with_main("missing(1)"));
    let file = invalid.to_str().unwrap();
    let plain = cli(&["run", file]);
    assert_eq!(plain.0, 1);
    assert_eq!(cli(&["run", file, "--call-trace", "9"]), plain);
}
