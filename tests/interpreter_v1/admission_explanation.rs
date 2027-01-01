//! `interpret --explain-admission` against the refusals of the ordinary routes.
use super::{cli, interpret_case, write_temp};
use crate::temp_dir::TempDir;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;

const TYPES: &str = r#"
@id("app.packet")
record Packet {
    @id("app.packet.payload") payload: Bytes,
    @id("app.packet.marker") marker: i64,
}
@id("app.point")
record Point { @id("app.point.x") x: i64, }
@id("app.meter")
class Meter {
    @id("app.meter.reading") reading: i64,
    @id("app.meter.point") point: Point,
    @id("app.meter.identity")
    fn identity(self: Meter) -> Meter { self }
}
"#;
const UPDATE: &str = r#"
@id("app.update")
fn update(n: i64) -> i64 {
    let packet = Packet { payload: bytes_zeroed(2usize), marker: 0, };
    let moved = packet with { marker: n, };
    moved.marker
}
"#;
const PROJECT: &str = r#"
@id("app.project")
fn project(n: i64) -> i64 {
    let meter = Meter { reading: n, point: Point { x: 2 } };
    meter.identity().reading
}
"#;
/// `update` is behind both branches, `project` behind the branch with a recursive call.
/// Nothing reaches `stray`.
const CALLS: &str = r#"
@id("app.stray")
fn stray(n: i64) -> i64 {
    let packet = Packet { payload: bytes_zeroed(2usize), marker: 0, };
    let moved = packet with { marker: n, };
    moved.marker
}
@id("app.right")
fn right(n: i64) -> i64 { update(0) + descend(n) + project(n) }
@id("app.descend")
fn descend(n: i64) -> i64 { if n == 0 { 0 } else { descend(n - 1) } }
@id("app.left")
fn left(n: i64) -> i64 { update(n) }
@id("app.main")
fn main() -> i64 { right(1) + left(2) }
"#;
const UPDATE_REPAIRED: &str = "\n@id(\"app.update\")\nfn update(n: i64) -> i64 { n }\n";
const PROJECT_REPAIRED: &str = "\n@id(\"app.project\")\nfn project(n: i64) -> i64 { n }\n";

fn application(update: &str, project: &str) -> String {
    format!("module explain.app;\n{TYPES}{update}{project}{CALLS}")
}

fn invoke(path: &Path, function: &str, flags: &[&str]) -> (i32, String, String) {
    let mut args = vec![
        "interpret",
        path.to_str().unwrap(),
        "--function",
        function,
        "--explain-admission",
    ];
    args.extend_from_slice(flags);
    cli(&args)
}

fn explained(path: &Path, function: &str, flags: &[&str], exit: i32) -> Value {
    let mut all = vec!["--json"];
    all.extend_from_slice(flags);
    let (code, output, error) = invoke(path, function, &all);
    assert_eq!((code, error.as_str()), (exit, ""), "{output}");
    let report: Value = serde_json::from_str(&output).unwrap();
    assert_eq!(
        report["schema"], "semaprax.interpreter-admission.v1",
        "{report}"
    );
    assert_eq!(report["authority"], "none");
    assert_eq!(output, format!("{report}\n"));
    report
}

fn rows(report: &Value) -> &Vec<Value> {
    report["blockers"].as_array().unwrap()
}

fn row<'a>(report: &'a Value, function: &str, reason: &str) -> &'a Value {
    let mut found = rows(report)
        .iter()
        .filter(|row| row["function"] == function && row["reason"] == reason);
    let row = found
        .next()
        .unwrap_or_else(|| panic!("{function}: {report}"));
    assert!(found.next().is_none(), "{function} twice: {report}");
    row
}

fn path_ids(row: &Value) -> Vec<&str> {
    let steps = row["path"].as_array().unwrap();
    steps
        .iter()
        .map(|step| step["id"].as_str().unwrap())
        .collect()
}

/// The text of a place, whose line must be the one of its first byte.
fn slice<'a>(source: &'a str, place: &Value) -> &'a str {
    let at = |name: &str| place[name].as_u64().unwrap() as usize;
    assert_eq!(
        at("line"),
        source[..at("start")].matches('\n').count() + 1,
        "{place}"
    );
    &source[at("start")..at("end")]
}

#[test]
fn each_reachable_refusal_has_one_shortest_path_and_its_place() {
    let source = application(UPDATE, PROJECT);
    let path = write_temp(&source);
    let report = explained(&path, "app.main", &[], 1);
    assert_eq!(report["decision"], "blocked");
    assert_eq!(report["profile"], Value::Null);
    assert_eq!(report["omitted"], 0);

    // The primary reason is the one of the ordinary route.
    let refusal = interpret_case(&path, "app.main", &[]).unwrap_err();
    assert_eq!(report["primary"]["code"], refusal[0].code);
    assert_eq!(report["primary"]["message"], &*refusal[0].message);
    assert_eq!(
        report["primary"]["help"].as_str(),
        refusal[0].help.as_deref()
    );
    assert_eq!(rows(&report)[0]["primary"], true);
    assert_eq!(rows(&report)[0]["message"], report["primary"]["message"]);
    assert!(rows(&report)[1..].iter().all(|row| row["primary"] == false));

    // Neither the recursion nor `stray` adds a blocker.
    let functions: BTreeSet<&str> = rows(&report)
        .iter()
        .map(|row| row["function"].as_str().unwrap())
        .collect();
    assert_eq!(functions, BTreeSet::from(["app.project", "app.update"]));

    // Both paths to `update` have three steps; the identities decide.
    let update = row(&report, "app.update", "record_update");
    assert_eq!(path_ids(update), ["app.main", "app.left", "app.update"]);
    assert_eq!(update["path_length"], 3);
    assert_eq!(update["path_omitted"], Value::Null);
    assert_eq!(update["location"]["file"], path.to_str().unwrap());
    assert!(slice(&source, &update["location"]).contains("marker: n"));
    assert!(slice(&source, &update["declared"]).contains("fn update"));
    assert_eq!(update["path"][0]["call"], Value::Null);
    assert!(slice(&source, &update["path"][1]["call"]).contains("left(2)"));
    assert!(slice(&source, &update["path"][2]["call"]).contains("update(n)"));

    let project = row(&report, "app.project", "record_projection");
    assert_eq!(path_ids(project), ["app.main", "app.right", "app.project"]);
    assert!(slice(&source, &project["location"]).contains("reading"));

    // The same bytes again, and the same facts for a person.
    assert_eq!(explained(&path, "main", &[], 1), report);
    let (code, text, error) = invoke(&path, "app.main", &[]);
    assert_eq!((code, error.as_str()), (1, ""));
    for part in [
        "blocked: the reference interpreter does not take app.main\nSPX-F102: ",
        "record_update in app.update at ",
        "record_projection in app.project at ",
        " (reported first)\n",
        "  app.main\n  -> app.left, called at ",
        "\nhelp: ",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
}

#[test]
fn one_explanation_replaces_a_refusal_for_each_repair() {
    // Today: one refusal, one repair, and again.
    let (mut update, mut project) = (UPDATE, PROJECT);
    let mut refusals = 0;
    let value = loop {
        let path = write_temp(&application(update, project));
        match interpret_case(&path, "app.main", &[]) {
            Ok(envelope) => break envelope,
            Err(errors) if errors[0].message.contains("app.update") => update = UPDATE_REPAIRED,
            Err(errors) if errors[0].message.contains("app.project") => project = PROJECT_REPAIRED,
            Err(errors) => panic!("{errors:?}"),
        }
        refusals += 1;
        assert!(refusals <= 2);
    };
    assert_eq!(refusals, 2);
    let value: Value = serde_json::from_str(&value).unwrap();
    assert_eq!(value["payload"]["outcome"]["value"], "3");

    // With the report: every repair after one refusal.
    let path = write_temp(&application(UPDATE, PROJECT));
    let report = explained(&path, "app.main", &[], 1);
    let named = |id: &str| rows(&report).iter().any(|row| row["function"] == id);
    let update = if named("app.update") {
        UPDATE_REPAIRED
    } else {
        UPDATE
    };
    let project = if named("app.project") {
        PROJECT_REPAIRED
    } else {
        PROJECT
    };
    let path = write_temp(&application(update, project));
    interpret_case(&path, "app.main", &[]).unwrap();
    let admitted = explained(&path, "app.main", &[], 0);
    assert_eq!(admitted["decision"], "admitted");
    assert_eq!(admitted["profile"], "canonical");
    assert_eq!(admitted["primary"], Value::Null);
    assert!(rows(&admitted).is_empty());
}

#[test]
fn an_admitted_entry_is_not_run_and_a_refused_signature_has_a_place() {
    let source = "module explain.entry;\n@id(\"app.fail\")\nfn fail() -> i64 { 1 / 0 }\n@id(\"app.main\")\nfn main() -> i64 { fail() }\n@id(\"app.owned\")\nfn owned() -> Bytes { bytes_zeroed(2usize) }\n";
    let path = write_temp(source);
    let report = explained(&path, "app.main", &[], 0);
    assert_eq!(report["decision"], "admitted");
    assert!(report.get("outcome").is_none());

    let report = explained(&path, "app.owned", &[], 1);
    let refusal = interpret_case(&path, "app.owned", &[]).unwrap_err();
    assert_eq!(report["primary"]["message"], &*refusal[0].message);
    let first = &rows(&report)[0];
    assert_eq!(first["reason"], "unsupported_result_type");
    assert_eq!(first["expression"], Value::Null);
    assert_eq!(slice(source, &first["location"]), "owned");
    assert_eq!(path_ids(first), ["app.owned"]);
}

#[test]
fn a_stale_revision_and_bad_options_have_no_report() {
    let source = application(UPDATE, PROJECT);
    let path = write_temp(&source);
    let report = explained(&path, "app.main", &[], 1);
    let revision = report["revision"].as_str().unwrap();
    let bound = ["--revision", revision];
    assert_eq!(explained(&path, "app.main", &bound, 1), report);
    std::fs::write(&path, source.replace("left(2)", "left(3)")).unwrap();
    let (code, output, error) = invoke(&path, "app.main", &bound);
    assert_eq!((code, output.as_str()), (1, ""));
    assert!(error.contains("SPX-F106"), "{error}");

    for (function, flags, status, needle) in [
        ("app.none", vec![], 1, "SPX-F102"),
        ("app.main", vec!["--max-bytes", "1"], 2, "SPX-F101"),
        ("app.main", vec!["--explain-admission"], 2, "interpret"),
        ("app.main", vec!["--json", "--json"], 2, "interpret"),
        ("app.main", vec!["--revision"], 2, "interpret"),
        ("app.main", vec!["--arg", "1"], 2, "interpret"),
        ("app.main", vec!["--failure-site"], 2, "interpret"),
    ] {
        let (code, output, error) = invoke(&path, function, &flags);
        assert_eq!((code, output.as_str()), (status, ""), "{flags:?}: {error}");
        assert!(error.contains(needle), "{flags:?}: {error}");
    }
    // A flag-shaped argument value selects no report.
    let (_, output, error) = cli(&[
        "interpret",
        path.to_str().unwrap(),
        "--function",
        "app.main",
        "--arg",
        "--explain-admission",
    ]);
    assert!(output.is_empty() && error.contains("SPX-F1"), "{error}");
}

#[test]
fn a_deep_chain_keeps_both_ends_within_every_byte_limit() {
    const DEPTH: usize = 300;
    let mut source = format!("module explain.deep;\n{TYPES}{UPDATE}{PROJECT}");
    for at in 0..DEPTH {
        let callee = if at + 1 == DEPTH {
            "update(n) + project(n)".to_owned()
        } else {
            format!("step_{}(n)", at + 1)
        };
        source.push_str(&format!(
            "@id(\"app.step.{at}\")\nfn step_{at}(n: i64) -> i64 {{ {callee} }}\n"
        ));
    }
    source.push_str("@id(\"app.main\")\nfn main() -> i64 { step_0(1) }\n");
    let path = write_temp(&source);
    let report = explained(&path, "app.main", &[], 1);
    assert_eq!(report["omitted"], 0);
    let total = rows(&report).len();
    let update = row(&report, "app.update", "record_update");
    let ids = path_ids(update);
    assert_eq!(ids.len(), 32);
    assert_eq!(ids[..2], ["app.main", "app.step.0"]);
    assert_eq!(ids[30..], ["app.step.299", "app.update"]);
    assert_eq!(update["path_length"], DEPTH + 2);
    assert_eq!(
        update["path_omitted"],
        serde_json::json!({"after": 16, "count": DEPTH + 2 - 32})
    );

    for limit in [2048usize, 4096, 8192, 16384] {
        let text = limit.to_string();
        let flags = ["--json", "--max-bytes", text.as_str()];
        let (code, output, error) = invoke(&path, "app.main", &flags);
        assert_eq!((code, error.as_str()), (1, ""), "{output}");
        assert!(output.len() <= limit, "{limit}: {}", output.len());
        let cut: Value = serde_json::from_str(&output).unwrap();
        // Less detail never changes the decision or its first reason.
        assert_eq!(cut["decision"], "blocked");
        assert_eq!(cut["primary"], report["primary"]);
        let omitted = cut["omitted"].as_u64().unwrap() as usize;
        assert_eq!(rows(&cut).len() + omitted, total);
        assert!(limit < 4096 || !rows(&cut).is_empty(), "{output}");
        let (_, person, _) = invoke(&path, "app.main", &flags[1..]);
        assert!(!person.is_empty() && person.len() <= limit);
        assert_eq!(person.contains("\nomitted: "), omitted > 0, "{person}");
    }
}

#[test]
fn an_imported_helper_is_placed_in_its_own_file() {
    let root = TempDir::new_canonical("admission-explanation");
    std::fs::create_dir(root.join("src")).unwrap();
    std::fs::write(
        root.join("semaprax.toml"),
        "schema = \"semaprax.project.v1\"\nname = \"explain\"\nentry = \"explain.app\"\nsources = [\"src/app.spx\", \"src/core.spx\", \"src/tests.spx\"]\nweb_exports = [\"app.public\"]\ntests = [\"explain.tests\"]\n",
    )
    .unwrap();
    let write = |name: &str, source: &str| {
        let program = semaprax::parse(source, name).unwrap();
        let text = semaprax::format::canonical(&program);
        std::fs::write(root.join("src").join(name), &text).unwrap();
        text
    };
    let app = write(
        "app.spx",
        "module explain.app;\nuse function @id(\"app.update\") from explain.core as change;\n@id(\"app.main\")\nfn main() -> i64 { change(1) }\n@id(\"app.public\")\nfn public_value() -> i64 { 0 }\n",
    );
    let core = write(
        "core.spx",
        &format!("module explain.core;\n{TYPES}{UPDATE}"),
    );
    write(
        "tests.spx",
        "module explain.tests;\n@id(\"tests.main\")\nfn main() -> i64 { 0 }\n",
    );

    let report = explained(&root, "app.main", &[], 1);
    assert_eq!(report["route"], "run");
    let (exit, output, _) = invoke(&root, "tests.main", &["--json"]);
    assert_eq!(exit, 1, "{output}");
    assert!(
        !output.contains("semaprax.interpreter-admission.v1"),
        "{output}"
    );
    let (exit, _, output) = invoke(&root, "app.main", &["--revision", "stale"]);
    assert_eq!(exit, 1, "{output}");
    assert!(output.contains("SPX-F106"), "{output}");
    let update = row(&report, "app.update", "record_update");
    assert_eq!(path_ids(update), ["app.main", "app.update"]);
    assert_eq!(update["location"]["file"], "src/core.spx");
    assert!(slice(&core, &update["location"]).contains("marker: n"));
    let call = &update["path"][1]["call"];
    assert_eq!(call["file"], "src/app.spx");
    assert!(slice(&app, call).contains("change(1)"));

    let (code, _, error) = cli(&["run", root.to_str().unwrap()]);
    assert_eq!(code, 1);
    assert!(
        error.contains(report["primary"]["message"].as_str().unwrap()),
        "{error}"
    );
}
