//! The explanation of a refused backend, against the emitters that refuse.

use semaprax::ast::Program;
use semaprax::backend_blockers::{explain, Decision, Explanation, Target};
use semaprax::diagnostic::Diagnostic;
use semaprax::project::{without_unreached, ProjectManifest};
use semaprax::{codegen, graph, wasm};
use serde_json::{json, Value};

/// `first` and `second` are blocked branches, `inner` is behind the blocked
/// `first`, and both branches share the recursive `via_common`, which reaches
/// `last`. Nothing reaches `stray`.
const SOURCE: &str = r#"@id("app.inner") fn inner(seed: i64) -> i64 yields i64 -> i64 {
    let answer = yield seed;
    answer
}
@id("app.first") fn first(seed: i64) -> i64 yields i64 -> i64 {
    let start = inner(seed);
    let answer = yield start;
    answer
}
@id("app.second") fn second(seed: i64) -> i64 yields i64 -> i64 {
    let answer = yield seed;
    answer
}
@id("app.last") fn last(seed: i64) -> i64 yields i64 -> i64 {
    let answer = yield seed;
    answer
}
@id("app.shared") fn via_common(n: i64) -> i64 {
    if n == 0 { last(0) } else { via_common(n - 1) }
}
@id("app.left") fn left(n: i64) -> i64 { first(n) + via_common(n) }
@id("app.right") fn right(n: i64) -> i64 { second(n) + via_common(n) }
"#;
const STRAY: &str = r#"@id("app.stray") fn stray(seed: i64) -> i64 yields i64 -> i64 {
    let answer = yield seed;
    answer
}
"#;
const MAIN: &str = "@id(\"app.main\") fn main() -> i64 { left(1) + right(2) }\n";
/// A record anywhere selects the aggregate Core Wasm emitter.
const RECORD: &str = "@id(\"app.Pair\") record Pair { @id(\"app.Pair.left\") left: i64, }\n";

const TARGETS: [(Target, &str); 2] = [(Target::Native, "SPX-B116"), (Target::CoreWasm, "SPX-W126")];

fn program(parts: &[&str]) -> Program {
    let source = format!("module app.blockers;\n{}", parts.concat());
    semaprax::parse(&source, "blockers.spx").unwrap()
}

fn repaired() -> String {
    SOURCE
        .replace(" yields i64 -> i64", "")
        .replace("= yield ", "= ")
}

/// The ordinary focused build of `program` from `main`.
fn build(program: &Program, target: Target) -> Result<(), Diagnostic> {
    match target {
        Target::Native => codegen::emit_c(program).map(drop),
        Target::CoreWasm => wasm::emit_module(program).map(drop),
        // `tests/projections/build_matrix.rs` compares real packages.
        Target::Web => unreachable!("no Web package here"),
    }
}

fn explained(program: &Program, target: Target, max_bytes: usize) -> (Explanation, Value) {
    let revision = graph::revision(program);
    let result = explain(program, &revision, "app.main", target, None, max_bytes).unwrap();
    assert!(result.report.len() <= max_bytes);
    let report = serde_json::from_str(&result.report).unwrap();
    (result, report)
}

fn blockers(report: &Value) -> &Vec<Value> {
    report["source"]["blockers"].as_array().unwrap()
}

#[test]
fn every_blocked_declaration_has_its_shortest_path_on_each_emitter() {
    for record in ["", RECORD] {
        let program = program(&[record, SOURCE, STRAY, MAIN]);
        for (target, code) in TARGETS {
            let (result, report) = explained(&program, target, 1 << 16);
            assert_eq!(result.decision, Decision::Blocked);
            assert_eq!(report["decision"], "blocked");
            assert_eq!(report["source"]["compiled"], "whole_program");
            assert_eq!(report["external_tools"]["status"], "unobserved");
            let rows = blockers(&report);
            let paths = rows
                .iter()
                .map(|row| (row["id"].as_str().unwrap(), row["path"].clone()))
                .collect::<Vec<_>>();
            assert_eq!(
                paths,
                [
                    ("app.first", json!(["app.main", "app.left", "app.first"])),
                    ("app.second", json!(["app.main", "app.right", "app.second"])),
                    (
                        "app.inner",
                        json!(["app.main", "app.left", "app.first", "app.inner"])
                    ),
                    (
                        "app.last",
                        json!(["app.main", "app.left", "app.shared", "app.last"])
                    ),
                    ("app.stray", Value::Null),
                ]
            );
            assert!(rows.iter().all(|row| row["code"] == code));
            assert_eq!(rows[4]["reach"], "unreached");

            // Both branches reach `last`, and the recursion adds no path.
            let source = &report["source"];
            assert_eq!(
                source["segments"],
                json!([
                    [null, "app.main"],
                    [0, "app.left"],
                    [0, "app.right"],
                    [1, "app.first"],
                    [1, "app.shared"],
                    [2, "app.second"],
                    [2, "app.shared"],
                    [3, "app.inner"],
                    [4, "app.last"],
                    [6, "app.last"],
                ])
            );
            let routes = rows.iter().map(|row| row["routes"].clone());
            assert_eq!(
                routes.collect::<Value>(),
                json!([[3], [5], [7], [8, 9], []])
            );
            assert_eq!(source["routes_complete"], true);
            assert_eq!(
                source["detach"],
                json!([["app.main", "app.left"], ["app.main", "app.right"]])
            );
            assert_eq!(report["host"]["imports"], Value::Null);

            // The ordinary build stops at the first of them, `inner`.
            let refusal = build(&program, target).unwrap_err();
            let span = refusal.span.unwrap();
            assert_eq!(rows[2]["code"], refusal.code);
            assert_eq!(rows[2]["message"], &*refusal.message);
            assert_eq!(rows[2]["location"]["start"], span.start);
            assert_eq!(rows[2]["location"]["line"], span.line);
            // Recording has ended, and the answer does not change.
            assert_eq!(explained(&program, target, 1 << 16).0.report, result.report);
        }
    }
}

#[test]
fn a_repaired_program_is_admitted_as_its_build_is() {
    let fixed = repaired();
    for record in ["", RECORD] {
        for (target, _) in TARGETS {
            let whole = program(&[record, &fixed, MAIN]);
            build(&whole, target).unwrap();
            let (result, report) = explained(&whole, target, 1 << 16);
            assert_eq!(result.decision, Decision::Admitted);
            assert!(blockers(&report).is_empty());
            assert_eq!(report["source"]["detach"], Value::Null);
            let imports = &report["host"]["imports"];
            assert_eq!(imports.is_array(), target == Target::CoreWasm);

            // `build` leaves the unreached `stray` out, and the report says so.
            let stray = program(&[record, &fixed, STRAY, MAIN]);
            build(&stray, target).unwrap_err();
            build(&without_unreached(&stray, &[]).unwrap(), target).unwrap();
            let (result, report) = explained(&stray, target, 1 << 16);
            assert_eq!(result.decision, Decision::Admitted);
            assert_eq!(report["source"]["compiled"], "reached_part");
            assert_eq!(blockers(&report)[0]["reach"], "unreached");
        }
    }
}

#[test]
fn a_whole_module_restriction_has_no_call_path() {
    let token = "@id(\"app.token\") resource Token { @id(\"app.token.drop\") drop trivial; }\n";
    let program = program(&[token, "@id(\"app.main\") fn main() -> i64 { 0 }\n"]);
    let refusal = build(&program, Target::Native).unwrap_err();
    let (result, report) = explained(&program, Target::Native, 1 << 16);
    assert_eq!(result.decision, Decision::Blocked);
    let row = &blockers(&report)[0];
    assert_eq!(row["scope"], "module");
    assert_eq!(row["code"], refusal.code);
    assert_eq!(row["path"], Value::Null);
    assert_eq!(
        report["source"]["unobserved"],
        json!(["declarations_after_module_refusal"])
    );
}

#[test]
fn a_selected_export_is_its_own_entry() {
    let program = program(&[SOURCE, MAIN]);
    let revision = graph::revision(&program);
    let run = |target| explain(&program, &revision, "app.right", target, None, 1 << 16);
    let report: Value = serde_json::from_str(&run(Target::CoreWasm).unwrap().report).unwrap();
    let export = ["app.right".to_owned()];
    let refusal = wasm::emit_module_with_scalar_exports(&program, &export).unwrap_err();
    assert!(blockers(&report)
        .iter()
        .any(|row| row["code"] == refusal.code));
    let second = &blockers(&report)[0];
    assert_eq!(second["path"], json!(["app.right", "app.second"]));
    assert_eq!(run(Target::Native).unwrap_err()[0].code, "SPX-B103");
}

#[test]
fn stale_unknown_and_undersized_requests_have_no_explanation() {
    let old = graph::revision(&program(&[SOURCE, MAIN]));
    let program = program(&[&repaired(), MAIN]);
    let revision = graph::revision(&program);
    let code = |revision: &str, entry: &str, bytes: usize| {
        explain(&program, revision, entry, Target::Native, None, bytes).unwrap_err()[0].code
    };
    assert_eq!(code(&old, "app.main", 1 << 16), "SPX-G527");
    assert_eq!(code(&revision, "app.absent", 1 << 16), "SPX-G404");
    assert_eq!(code(&revision, "app.main", 16), "SPX-G004");
}

#[test]
fn omitted_blockers_are_counted_and_stay_blocking() {
    let program = program(&[SOURCE, STRAY, MAIN]);
    let (full, _) = explained(&program, Target::Native, 1 << 16);
    assert_eq!(full.omitted, 0);
    // Routes go before blockers do.
    let (cut, report) = explained(&program, Target::Native, full.report.len() - 1);
    assert_eq!(cut.omitted, 0);
    assert_eq!(report["source"]["routes_complete"], false);
    let (cut, report) = explained(&program, Target::Native, full.report.len() / 2);
    assert_eq!(cut.decision, Decision::Blocked);
    assert!(cut.omitted > 0);
    assert_eq!(report["source"]["omitted"], cut.omitted);
    assert_eq!(blockers(&report).len() + cut.omitted, 5);
    assert_eq!(report["source"]["routes_complete"], false);
    let mut minimal = report.clone();
    minimal["source"]["blockers"] = json!([]);
    minimal["source"]["omitted"] = json!(5);
    minimal["source"]["segments"] = json!([]);
    let (_, empty) = explained(&program, Target::Native, minimal.to_string().len());
    assert!(blockers(&empty).is_empty());
    assert_eq!(empty["source"]["routes_complete"], false);
}

#[test]
fn exponentially_many_routes_are_cut_and_marked() {
    use std::fmt::Write as _;
    let mut source = String::from(
        "@id(\"app.s16\") fn s16(n: i64) -> i64 yields i64 -> i64 { let a = yield n; a }\n",
    );
    for level in (0..16).rev() {
        let next = level + 1;
        for side in ["l", "r"] {
            writeln!(
                source,
                "@id(\"app.{side}{level}\") fn {side}{level}(n: i64) -> i64 {{ s{next}(n) }}"
            )
            .unwrap();
        }
        writeln!(
            source,
            "@id(\"app.s{level}\") fn s{level}(n: i64) -> i64 {{ l{level}(n) + r{level}(n) }}"
        )
        .unwrap();
    }
    source.push_str("@id(\"app.main\") fn main() -> i64 { s0(1) }\n");
    let (result, report) = explained(&program(&[&source]), Target::Native, 1 << 16);
    assert_eq!((result.decision, result.omitted), (Decision::Blocked, 0));
    assert_eq!(report["source"]["routes_complete"], false);
    let row = &blockers(&report)[0];
    assert_eq!(row["id"], "app.s16");
    assert_eq!(row["path"].as_array().unwrap().len(), 34);
    assert_eq!(report["source"]["detach"].as_array().unwrap().len(), 1);
}

#[test]
fn a_manifest_refusal_is_separate_from_the_source() {
    let manifest = ProjectManifest::parse(
        r#"schema = "semaprax.manifest.v1"

[package]
name = "blockers"
version = "0.1.0"

[modules]
entry = "app.blockers"
sources = ["src/app.spx", "src/tests.spx"]
tests = ["app.tests"]

[exports]
web = ["app.left"]

[targets]
matrix = ["native64"]
"#,
    )
    .unwrap();
    let program = program(&[&repaired(), MAIN]);
    let revision = graph::revision(&program);
    for (target, decision) in [
        (Target::Native, Decision::Admitted),
        (Target::CoreWasm, Decision::Blocked),
    ] {
        let manifest = Some(&manifest);
        let result = explain(&program, &revision, "app.main", target, manifest, 1 << 16).unwrap();
        assert_eq!(result.decision, decision);
        let report: Value = serde_json::from_str(&result.report).unwrap();
        assert_eq!(report["source"]["admitted"], true);
        let code = match decision {
            Decision::Blocked => json!("SPX-J122"),
            _ => Value::Null,
        };
        assert_eq!(report["manifest"]["code"], code);
    }
}

#[test]
fn web_exports_report_the_overriding_output_refusal() {
    let program = program(&[
        "permit { process.stdout.write }\n",
        SOURCE,
        r#"@id("app.main") fn main() -> i64 uses { process.stdout.write } {
            let line = [65u8];
            let written = stdout_write(array_as_slice(line));
            left(1) + right(2)
        }"#,
    ]);
    let revision = graph::revision(&program);
    let explained = explain(&program, &revision, "app.right", Target::Web, None, 1 << 16).unwrap();
    let report: Value = serde_json::from_str(&explained.report).unwrap();
    let output = std::env::temp_dir().join(format!("spx-refused-export-{}", std::process::id()));
    let error = wasm::build_web_with_scalar_exports(&program, &output, &["app.right".to_owned()])
        .unwrap_err();
    assert_eq!(error.code, "SPX-W116");
    assert_eq!(blockers(&report)[0]["scope"], "module");
    assert_eq!(blockers(&report)[0]["code"], error.code);
    assert!(!output.exists());
}
