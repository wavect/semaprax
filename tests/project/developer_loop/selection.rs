use super::*;
use crate::cli_fixture::Fixture;
use serde_json::{json, Value};
use std::fs;

const ADD: &str = "calculator.tests.test_add";
const DIV: &str = "calculator.tests.test_divide_by_zero";
const SUB: &str = "calculator.tests.test_subtract";

fn named(label: &str) -> Fixture {
    let f = fixture(label);
    let path = f.root.join("src/tests.spx");
    let source = fs::read_to_string(&path).unwrap();
    // Distinguish the very similar IDs and make main fail independently.
    let source = replace_exactly_once(&source, "== 42 && subtract", "== 43 && subtract");
    fs::write(
        &path,
        format!(
        "{source}{NAMED_CASES}\n@id(\"{ADD}.more\")\nfn test_add_more() -> i64\n{{\n    99\n}}\n"
    ),
    )
    .unwrap();
    f
}

fn request(f: &Fixture, flags: &[&str], code: i32) -> Value {
    let output = cli(&f.root, &[&["test", "--json"][..], flags].concat());
    assert_eq!(output.status.code(), Some(code), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    let line = stdout(&output).strip_suffix('\n').unwrap();
    let value: Value = serde_json::from_str(line).unwrap();
    if value.get("code").is_none() {
        assert_eq!(value["schema"], "semaprax.project-test-selection.v1");
        assert_eq!(value["suite_executed"], false);
        let (prefix, _) = line.rsplit_once(",\"payload_digest\":").unwrap();
        assert_eq!(
            value["payload_digest"],
            domain_digest(
                b"semaprax.project-test-selection.payload.v1\0",
                format!("{prefix}}}").as_bytes()
            )
        );
        assert!(semaprax::project::verify_execution_envelope(line).is_err());
    }
    value
}

#[test]
fn discovery_lists_roots_without_fuel_or_pass_claim_even_when_main_fails() {
    let f = named("test-list");
    let before = inventory(&f.root);
    let list = request(&f, &["--list", "--max-steps", "1"], 0);
    assert_eq!(
        list,
        request(&f, &["--manifest-path", "semaprax.toml", "--list"], 0)
    );
    assert_eq!(list["mode"], "list");
    assert_eq!(list["main"], "calculator.tests.main");
    assert_eq!(list["module"], "calculator.tests");
    assert_eq!(list["available"], 4);
    assert_eq!(list["selected"], 0);
    assert_eq!(list["passed"], Value::Null);
    assert_eq!(
        list["cases"],
        json!([
            {"stable_id": ADD,"name":"test_add"},
            {"stable_id": format!("{ADD}.more"), "name":"test_add_more"},
            {"stable_id": DIV,"name":"test_divide_by_zero"},
            {"stable_id": SUB,"name":"test_subtract"}
        ])
    );
    assert_eq!(
        list["skipped"],
        json!([{"name":"test_helper","reason":"it takes parameters"}])
    );
    let all = cli(&f.root, &["test", "--json"]);
    let suite: Value = serde_json::from_slice(&all.stdout).unwrap();
    assert_eq!(suite["outcome"]["value"], "1");
    assert_eq!(suite["cases"].as_array().unwrap().len(), 4);
    assert_eq!(inventory(&f.root), before);
}

#[test]
fn selection_uses_exact_ids_without_scheduling_the_suite_or_prefixed_neighbor() {
    let f = named("test-single");
    let before = inventory(&f.root);
    let list = request(&f, &["--list"], 0);
    let revision = list["project_revision"].as_str().unwrap();
    let run = request(&f, &["--if-revision", revision, "--case", ADD], 0);
    assert_eq!(run["mode"], "selected");
    assert_eq!(run["passed"], true);
    assert_eq!(run["project_revision"], revision);
    assert_eq!(run["available"], 4);
    assert_eq!(run["selected"], 1);
    assert_eq!(run["cases"].as_array().unwrap().len(), 1);
    assert_eq!(run["cases"][0]["stable_id"], ADD);
    assert_eq!(run["cases"][0]["outcome"]["value"], "0");
    assert!(run.get("skipped").is_none());
    assert_eq!(inventory(&f.root), before);
}

#[test]
fn order_and_failure_details_match_the_same_cases_in_the_full_suite() {
    let f = named("test-selected");
    let a = request(&f, &["--case", SUB, "--case", DIV], 1);
    let b = request(
        &f,
        &["--target", "interpreter", "--case", DIV, "--case", SUB],
        1,
    );
    assert_eq!(a, b);
    let all = cli(&f.root, &["test", "--json"]);
    let suite: Value = serde_json::from_slice(&all.stdout).unwrap();
    assert_eq!(a["cases"], json!([suite["cases"][2], suite["cases"][3]]));
    assert_eq!(a["passed"], false);
    assert_eq!(a["cases"][0]["outcome"]["failure"]["phase"], "requires");
    let exhausted = request(&f, &["--case", ADD, "--case", SUB, "--max-steps", "1"], 1);
    assert_eq!(exhausted["selected"], 2);
    for row in exhausted["cases"].as_array().unwrap() {
        assert_eq!(row["outcome"]["kind"], "fuel_exhausted");
        assert_eq!(row["fuel"]["max_steps"], 1);
    }
}

#[test]
fn stale_and_ineligible_requests_return_no_case_result() {
    let f = named("test-stale");
    let list = request(&f, &["--list"], 0);
    let revision = list["project_revision"].as_str().unwrap();
    let path = f.root.join("src/tests.spx");
    let source = fs::read_to_string(&path).unwrap();
    fs::write(&path, replace_exactly_once(&source, "    99\n", "    98\n")).unwrap();
    let out = cli(
        &f.root,
        &["test", "--lines", "--case", ADD, "--if-revision", revision],
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty() && String::from_utf8_lossy(&out.stderr).contains("SPX-F117"));
    for flags in [
        vec!["--case", ADD, "--if-revision", revision],
        vec!["--list", "--if-revision", revision],
        vec!["--case", DIV, "--case", "calculator.tests.test_helper"],
        vec!["--case", "calculator.tests.main"],
        vec!["--case", "test_add"],
        vec!["--case", "calculator.add"],
    ] {
        let refusal = request(&f, &flags, 1);
        assert_eq!(refusal["code"], "SPX-F117");
        assert!(refusal.get("cases").is_none());
    }
    let fresh = request(&f, &["--case", ADD], 0);
    assert_ne!(fresh["project_revision"], revision);
}

#[test]
fn no_cases_is_an_empty_inventory_and_overflow_never_returns_a_truncated_list() {
    let f = fixture("test-empty");
    let empty = cli(&f.root, &["test", "--lines", "--list"]);
    assert!(empty.status.success() && empty.stdout.is_empty());
    let list = request(&f, &["--list"], 0);
    assert_eq!(list["cases"], json!([]));
    assert!(list["passed"].is_null());
    let path = f.root.join("src/tests.spx");
    let mut source = fs::read_to_string(&path).unwrap();
    for n in 0..50 {
        source.push_str(&format!(
            "\n@id(\"calculator.tests.case{n}\")\nfn test_example{n}() -> i64\n{{\n    0\n}}\n"
        ));
    }
    fs::write(&path, source).unwrap();
    let large = request(&f, &["--list"], 0);
    assert_eq!(large["available"], 50);
    let limit = cli(&f.root, &["test", "--summary", "--max-bytes", "2048"]);
    assert_eq!(limit.status.code(), Some(1));
    assert!(limit.stdout.is_empty() && stderr(&limit).contains("SPX-F104"));
    let limit = cli(
        &f.root,
        &["test", "--lines", "--list", "--max-bytes", "2048"],
    );
    assert_eq!(limit.status.code(), Some(1));
    assert!(limit.stdout.is_empty() && String::from_utf8_lossy(&limit.stderr).contains("SPX-F104"));
    let refused = request(&f, &["--list", "--max-bytes", "2048"], 1);
    assert_eq!(refused["code"], "SPX-F104");
    assert!(refused.get("cases").is_none());
}

#[test]
fn invalid_selection_options_fail_before_project_loading() {
    let f = Fixture::new("test-flags");
    for flags in [
        vec!["test", "--list"],
        vec!["test", "--case", ADD],
        vec!["test", "--list", "--json", "--case", ADD],
        vec!["test", "--case", ADD, "--case", ADD, "--json"],
        vec!["test", "--case", ADD, "--target", "native", "--json"],
        vec!["test", "--list", "--if-revision", "abc", "--json"],
        vec!["run", "--list", "--json"],
    ] {
        let out = cli(&f.root, &flags);
        assert_eq!(out.status.code(), Some(2), "{flags:?}: {out:?}");
        assert!(out.stdout.is_empty());
    }
    let mut flags = vec!["test".to_owned(), "--json".to_owned()];
    for n in 0..65 {
        flags.extend(["--case".to_owned(), format!("case{n}")]);
    }
    assert_eq!(cli(&f.root, &flags).status.code(), Some(2));
}

#[test]
fn compact_views_bind_full_output_including_lf_and_retain_order_and_failure_kinds() {
    let f = named("test-brief");
    let stale = format!("sha256:{}", "0".repeat(64));
    let refused = request(&f, &["--list", "--brief", "--if-revision", &stale], 1);
    assert_eq!(refused["code"], "SPX-F117");
    assert!(refused.get("passed").is_none());
    for (flags, code) in [
        (vec!["--list"], 0),
        (vec!["--case", SUB, "--case", ADD, "--case", DIV], 1),
        (vec!["--case", ADD], 0),
        (vec!["--case", ADD, "--max-steps", "1"], 1),
    ] {
        let mut args = vec!["test", "--json"];
        args.extend_from_slice(&flags);
        let full = cli(&f.root, &args);
        args.push("--brief");
        let brief = cli(&f.root, &args);
        assert_eq!(full.status.code(), Some(code));
        assert_eq!(brief.status.code(), Some(code));
        assert!(brief.stdout.len() < full.stdout.len());
        let row: Value = serde_json::from_slice(&brief.stdout).unwrap();
        let data: Value = serde_json::from_slice(&full.stdout).unwrap();
        assert_eq!(row["schema"], "semaprax.project-test-selection-brief.v1");
        assert_eq!(
            row["evidence"],
            semaprax::audit_capsule::sha256_digest(&full.stdout)
        );
        for key in [
            "mode",
            "project_revision",
            "suite_executed",
            "passed",
            "selected",
            "available",
        ] {
            assert_eq!(row[key], data[key]);
        }
        let ids: Vec<_> = data["cases"]
            .as_array()
            .unwrap()
            .iter()
            .map(|case| &case["stable_id"])
            .collect();
        assert_eq!(row["cases"], json!(ids));
        if row["mode"] == "list" {
            assert_eq!(row["skipped"], 1);
            assert!(row.get("failures").is_none());
        } else if flags.contains(&DIV) {
            assert_eq!(
                row["failures"],
                json!([
                    {"index":1,"kind":"language_failure","domain_id":"semaprax.contract.v1","code":1,"phase":"requires"},
                    {"index":2,"kind":"returned","value":"2"}
                ])
            );
        } else if code == 0 {
            assert_eq!(row["failures"], json!([]));
        } else {
            assert_eq!(
                row["failures"],
                json!([{"index":0,"kind":"fuel_exhausted"}])
            );
        }
    }
    for flags in [
        vec!["test", "--brief", "--json"],
        vec!["test", "--brief", "--json", "--target", "native", "--list"],
        vec!["test", "--list", "--brief", "--brief", "--json"],
    ] {
        let out = cli(&f.root, &flags);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
    }
}

#[test]
fn lines_are_exact_and_preserve_limits_and_failure_status() {
    let f = named("test-lines");
    let list = request(&f, &["--list"], 0);
    let revision = list["project_revision"].as_str().unwrap();
    for (flags, code, expected) in [
        (
            vec!["--list"],
            0,
            format!("{ADD}\n{ADD}.more\n{DIV}\n{SUB}\n"),
        ),
        (
            vec!["--case", ADD, "--if-revision", revision],
            0,
            format!("PASS {ADD}\n"),
        ),
        (
            vec!["--case", SUB, "--case", ADD, "--case", DIV],
            1,
            format!("PASS {ADD}\nFAIL {DIV} requires\nFAIL {SUB} returned 2\n"),
        ),
        (
            vec!["--case", ADD, "--max-steps", "1"],
            1,
            format!("FAIL {ADD} fuel_exhausted\n"),
        ),
    ] {
        let out = cli(&f.root, &[&["test", "--lines"][..], &flags].concat());
        assert_eq!(out.status.code(), Some(code), "{out:?}");
        assert_eq!(stdout(&out), expected);
        assert!(out.stderr.is_empty());
    }
    for flags in [
        vec!["test", "--lines"],
        vec!["test", "--list", "--lines", "--brief"],
        vec!["test", "--list", "--lines", "--json"],
        vec!["test", "--list", "--lines", "--lines"],
        vec!["test", "--case", ADD, "--lines", "--target", "native"],
    ] {
        let out = cli(&f.root, &flags);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(out.stdout.is_empty());
    }
}

#[test]
fn summaries_count_selected_and_whole_suite_failures() {
    let f = named("test-summary");
    let selected = cli(&f.root, &["test", "--summary", "--case", ADD]);
    assert_eq!(selected.status.code(), Some(0));
    assert_eq!(stdout(&selected), "selected 1 passed 0 failed\n");
    let failed = cli(&f.root, &["test", "--summary", "--case", SUB]);
    assert_eq!(failed.status.code(), Some(1));
    assert_eq!(stdout(&failed), "selected 0 passed 1 failed\n");
    let whole = cli(&f.root, &["test", "--summary"]);
    assert_eq!(whole.status.code(), Some(1));
    assert_eq!(stdout(&whole), "suite 1 passed 4 failed 1 skipped\n");
    assert!(whole.stderr.is_empty());
    let json = cli(&f.root, &["test", "--json"]);
    let full: Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(json.status.code(), whole.status.code());
    assert_eq!(full["cases"].as_array().unwrap().len(), 4);
    let revision = full["project_revision"].as_str().unwrap();
    let mixed = cli(
        &f.root,
        &[
            "test",
            "--case",
            SUB,
            "--case",
            ADD,
            "--summary",
            "--if-revision",
            revision,
        ],
    );
    assert_eq!(mixed.status.code(), Some(1));
    assert_eq!(stdout(&mixed), "selected 1 passed 1 failed\n");
    let low = cli(
        &f.root,
        &["test", "--summary", "--max-steps", "1", "--case", ADD],
    );
    assert_eq!(low.status.code(), Some(1));
    assert_eq!(stdout(&low), "selected 0 passed 1 failed\n");
    let stale = format!("sha256:{}", "0".repeat(64));
    let refused = cli(
        &f.root,
        &["test", "--summary", "--case", ADD, "--if-revision", &stale],
    );
    assert_eq!(refused.status.code(), Some(1));
    assert!(refused.stdout.is_empty() && stderr(&refused).contains("SPX-F117"));
    for flags in [
        vec!["test", "--summary", "--summary"],
        vec!["run", "--summary"],
        vec!["test", "--summary", "--case", ADD, "--brief"],
        vec!["test", "--summary", "--if-revision", revision],
        vec!["test", "--summary", "--json"],
        vec!["test", "--summary", "--list"],
        vec!["test", "--summary", "--lines", "--case", ADD],
        vec!["test", "--summary", "--target", "native"],
    ] {
        let out = cli(&f.root, &flags);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
    }
}

#[test]
fn summary_counts_main_when_there_are_no_named_cases() {
    let f = fixture("summary-main");
    let ok = cli(&f.root, &["test", "--summary", "--target", "interpreter"]);
    assert_eq!(ok.status.code(), Some(0));
    assert_eq!(stdout(&ok), "suite 1 passed 0 failed 0 skipped\n");
    let path = f.root.join("src/tests.spx");
    let text = fs::read_to_string(&path).unwrap();
    fs::write(
        &path,
        replace_exactly_once(&text, "== 42 && subtract", "== 43 && subtract"),
    )
    .unwrap();
    let failed = cli(&f.root, &["test", "--summary"]);
    assert_eq!(failed.status.code(), Some(1));
    assert_eq!(stdout(&failed), "suite 0 passed 1 failed 0 skipped\n");
}
