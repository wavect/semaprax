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

/// The export profile of a module with a Copy record takes no function value.
/// `pairs` creates two closures, and `left` and the recursive `cycle` call it.
/// `work` does not reach `stray`.
const CLOSURES: &str = r#"@id("app.apply") fn apply(op: fn(i64) -> i64, n: i64) -> i64 { op(n) }
@id("app.fold") fn fold(op: fn(i64, i64) -> i64, n: i64) -> i64 { op(n, n) }
@id("app.pairs") fn pairs(seed: i64) -> i64 {
    apply(fn(v: i64) -> i64 { v + seed }, seed) + fold(fn(a: i64, b: i64) -> i64 { a * b + seed }, seed)
}
@id("app.stray") fn stray(n: i64) -> i64 { apply(fn(v: i64) -> i64 { v - n }, n) }
@id("app.cycle") fn cycle(n: i64) -> i64 { if n == 0 { pairs(0) } else { cycle(n - 1) } }
@id("app.left") fn left(n: i64) -> i64 { pairs(n) }
@id("app.work") fn work(n: i64) -> i64 { left(n) + cycle(n) }
@id("app.main") fn main() -> i64 { work(1) }
"#;

fn exported(program: &Program, max_bytes: usize) -> (Explanation, Value) {
    let revision = graph::revision(program);
    let target = Target::CoreWasm;
    let result = explain(program, &revision, "app.work", target, None, max_bytes).unwrap();
    assert!(result.report.len() <= max_bytes);
    let report: Value = serde_json::from_str(&result.report).unwrap();
    assert_eq!(report["revision"], revision);
    (result, report)
}

#[test]
fn a_refused_closure_has_its_source_its_parent_and_both_paths() {
    let whole = program(&[RECORD, CLOSURES]);
    // The refusal is one of the export profile: both builds of `main` pass.
    for (target, _) in TARGETS {
        build(&whole, target).unwrap();
        let (result, _) = explained(&whole, target, 1 << 16);
        assert_eq!(result.decision, Decision::Admitted);
    }

    let (result, report) = exported(&whole, 1 << 16);
    assert_eq!(result.decision, Decision::Blocked);
    let rows = blockers(&report);
    let ids = rows.iter().map(|row| row["id"].as_str().unwrap());
    assert_eq!(
        ids.collect::<Vec<_>>(),
        ["app.pairs", "app.apply", "app.fold", "app.stray"]
    );
    let source = format!("module app.blockers;\n{RECORD}{CLOSURES}");
    let written = |place: &Value| {
        let at = |key: &str| place[key].as_u64().unwrap() as usize;
        source[at("start")..at("end")].to_owned()
    };
    let first = &rows[0]["closure"];
    assert_eq!(rows[0]["location"], first["created"]);
    assert!(written(&first["created"]).starts_with("fn(v: i64) -> i64 { v + seed"));
    assert_eq!(first["parent"], "app.pairs");
    assert_eq!(first["refused"], "construction");
    let parent = ["app.work", "app.cycle", "app.pairs"];
    assert_eq!(rows[0]["path"], json!(parent));
    assert_eq!(first["construction"], json!(parent));
    // The body is entered by the indirect call in `apply`.
    assert_eq!(first["reach"], "entry");
    assert_eq!(
        first["application"],
        json!([
            "app.work",
            "app.cycle",
            "app.pairs",
            "app.apply",
            first["id"]
        ])
    );
    // One route through each caller, and none from the recursion.
    assert_eq!(rows[0]["routes"].as_array().unwrap().len(), 2);
    assert_eq!(report["source"]["routes_complete"], true);

    // The helpers are refused for their parameter, which is no closure.
    assert!(rows[1].get("closure").is_none());
    assert!(rows[2].get("closure").is_none());
    assert_eq!(rows[3]["reach"], "unreached");
    assert_eq!(rows[3]["closure"]["reach"], "unreached");
    assert_eq!(rows[3]["closure"]["construction"], Value::Null);
    assert_eq!(rows[3]["closure"]["application"], Value::Null);

    // The ordinary emitter stops at the first declaration, `apply`.
    let export = ["app.work".to_owned()];
    let refusal = wasm::emit_module_with_scalar_exports(&whole, &export).unwrap_err();
    assert_eq!(rows[1]["code"], refusal.code);
    assert_eq!(rows[1]["message"], &*refusal.message);
    assert_eq!(rows[1]["location"]["start"], refusal.span.unwrap().start);

    // Without the first closure the same parent is refused for the second.
    let second = CLOSURES.replace("apply(fn(v: i64) -> i64 { v + seed }, seed)", "seed");
    let (_, report) = exported(&program(&[RECORD, &second]), 1 << 16);
    let row = &blockers(&report)[0];
    assert_eq!(row["id"], "app.pairs");
    assert_ne!(row["closure"]["id"], first["id"]);
    assert_eq!(row["closure"]["application"][3], "app.fold");

    // Two closures that one call can enter: neither application is claimed.
    let shared = CLOSURES.replace(
        "fold(fn(a: i64, b: i64) -> i64 { a * b + seed }, seed)",
        "apply(fn(v: i64) -> i64 { v * seed }, seed)",
    );
    let (_, report) = exported(&program(&[RECORD, &shared]), 1 << 16);
    let closure = &blockers(&report)[0]["closure"];
    assert_eq!(closure["construction"], json!(parent));
    assert_eq!(closure["reach"], "unknown");
    assert_eq!(closure["application"], Value::Null);

    let stale = graph::revision(&program(&[RECORD, &second]));
    let target = Target::CoreWasm;
    let refused = explain(&whole, &stale, "app.work", target, None, 1 << 16).unwrap_err();
    assert_eq!(refused[0].code, "SPX-G527");
}

#[test]
fn a_refused_closure_is_located_within_a_byte_budget() {
    let whole = program(&[RECORD, CLOSURES]);
    let (full, report) = exported(&whole, 1 << 16);
    let mut smallest = report.clone();
    let source = &mut smallest["source"];
    source["blockers"] = json!([blockers(&report)[0]]);
    source["blockers"][0]["routes"] = json!([]);
    source["omitted"] = json!(3);
    source["segments"] = json!([]);
    source["routes_complete"] = json!(false);
    let row = source["blockers"][0].to_string().len();
    let closure = source["blockers"][0]["closure"].to_string().len();
    // A blocker is counted with its separator.
    let needed = smallest.to_string().len() + 1;
    let (cut, report) = exported(&whole, needed);
    assert_eq!(cut.omitted, 3);
    assert_eq!(report, smallest);
    let (none, report) = exported(&whole, needed - 1);
    assert_eq!(none.decision, Decision::Blocked);
    assert_eq!(none.omitted, 4);
    assert!(blockers(&report).is_empty());
    println!(
        "closure refusal bytes: full report {}, smallest budget {needed}, row {row}, closure {closure}",
        full.report.len()
    );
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

#[test]
fn profile_admission_uses_the_package_emitter_for_borrowed_slice_exports() {
    // The checked Project exports a borrowed byte slice. The ordinary
    // scalar exporter must refuse it even though its Useful Data package works.
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("examples/json-integer/semaprax.toml");
    semaprax::project::with_authenticated_project(&path, |snapshot| {
        snapshot.check()?;
        let revision = snapshot.retain_revision();
        let exports = revision.manifest().web_exports();
        let refused = semaprax::wasm::emit_resolved_module_with_scalar_exports(
            revision.public_api_program(),
            exports,
        )
        .unwrap_err();
        assert_eq!(refused.code, "SPX-W115", "{}", refused.message);
        let result = snapshot.explain_profile_build(
            Some("json.exact.read_document"),
            semaprax::backend_blockers::Target::Web,
            4096,
        )?;
        assert_eq!(
            result.decision,
            semaprax::backend_blockers::Decision::Admitted,
            "{}",
            result.report
        );
        Ok(())
    })
    .unwrap();
}
