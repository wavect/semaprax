//! Executable evidence for Declaration Query v1 (`semaprax query`).
//!
//! Proves the filters select by kind, name, identity prefix, effect, and call
//! relation over the documentation model, that the CLI prints the library's
//! bytes, that the JSON result names the graph revision, and that unknown
//! kinds or identities fail closed instead of matching nothing.

use crate::projection_support::{checked, command, root};
use std::path::Path;
use std::process::Output;
use std::sync::Arc;

use semaprax::project::{with_authenticated_project, ProjectRevision};
use semaprax::query::{self, QueryFilters};
use semaprax::{graph, verify};
use serde_json::json;

#[path = "query_projection/references.rs"]
mod references;

fn cli(arguments: &[&str]) -> Output {
    command("query").args(arguments).output().unwrap()
}

fn ids(result: &query::QueryResult) -> Vec<&str> {
    result
        .matches
        .iter()
        .map(|found| found.entry.id.as_str())
        .collect()
}

fn calculator_revision() -> Arc<ProjectRevision> {
    with_authenticated_project(
        &root().join("examples/calculator-project/semaprax.toml"),
        |snapshot| Ok(snapshot.retain_revision()),
    )
    .unwrap()
}

#[test]
fn filters_select_declarations_and_call_relations() {
    let path = root().join("examples/effects.spx");
    let (program, comments) = checked(&path);
    let all = query::run(&program, &comments, &QueryFilters::default()).unwrap();
    assert_eq!(ids(&all), ["clock.logical_tick", "app.main"]);
    assert_eq!(all.revision, graph::revision(&program));
    assert_eq!(all.module, "examples.effects");
    let main = all
        .matches
        .iter()
        .find(|found| found.entry.id == "app.main")
        .unwrap();
    assert_eq!(main.calls, ["clock.logical_tick"]);
    assert!(main.called_by.is_empty());
    let tick = &all.matches[0];
    assert!(tick.calls.is_empty());
    assert_eq!(tick.called_by, ["app.main"]);

    let by_effect = query::run(
        &program,
        &comments,
        &QueryFilters {
            effect: Some("clock.read".to_owned()),
            ..QueryFilters::default()
        },
    )
    .unwrap();
    assert_eq!(ids(&by_effect), ["clock.logical_tick", "app.main"]);
    let by_name = query::run(
        &program,
        &comments,
        &QueryFilters {
            kinds: vec!["function".to_owned()],
            name: Some("tick".to_owned()),
            ..QueryFilters::default()
        },
    )
    .unwrap();
    assert_eq!(ids(&by_name), ["clock.logical_tick"]);
    let callers = query::run(
        &program,
        &comments,
        &QueryFilters {
            calls: Some("clock.logical_tick".to_owned()),
            ..QueryFilters::default()
        },
    )
    .unwrap();
    assert_eq!(ids(&callers), ["app.main"]);
    let callees = query::run(
        &program,
        &comments,
        &QueryFilters {
            called_by: Some("app.main".to_owned()),
            ..QueryFilters::default()
        },
    )
    .unwrap();
    assert_eq!(ids(&callees), ["clock.logical_tick"]);
    let none = query::run(
        &program,
        &comments,
        &QueryFilters {
            id_prefix: Some("nothing.".to_owned()),
            ..QueryFilters::default()
        },
    )
    .unwrap();
    assert!(none.matches.is_empty());
    assert_eq!(query::text(&none), "");
}

#[test]
fn methods_records_and_fields_are_queryable_by_kind() {
    let path = root().join("examples/classes.spx");
    let (program, comments) = checked(&path);
    let methods = query::run(
        &program,
        &comments,
        &QueryFilters {
            kinds: vec!["method".to_owned()],
            ..QueryFilters::default()
        },
    )
    .unwrap();
    assert_eq!(
        ids(&methods),
        ["example.counter.get", "example.counter.bumped"]
    );
    for found in &methods.matches {
        assert!(found
            .entry
            .facts
            .iter()
            .any(|fact| fact.label == "Owner" && fact.values == ["example.counter"]));
    }
    let classes = query::run(
        &program,
        &comments,
        &QueryFilters {
            kinds: vec!["class".to_owned(), "record".to_owned()],
            ..QueryFilters::default()
        },
    )
    .unwrap();
    assert_eq!(ids(&classes), ["example.counter"]);
}

#[test]
fn cli_prints_the_library_text_and_json() {
    let path = root().join("examples/effects.spx");
    let (program, comments) = checked(&path);
    let result = query::run(
        &program,
        &comments,
        &QueryFilters {
            effect: Some("clock.read".to_owned()),
            ..QueryFilters::default()
        },
    )
    .unwrap();
    let text = cli(&["examples/effects.spx", "--effect", "clock.read"]);
    assert!(text.status.success());
    assert!(text.stderr.is_empty());
    assert_eq!(
        String::from_utf8(text.stdout).unwrap(),
        query::text(&result)
    );
    assert_eq!(
        query::text(&result),
        "function\tclock.logical_tick\tfn logical_tick(value: i64) -> i64\nfunction\tapp.main\tfn main() -> i64\n"
    );

    let json = cli(&["--json", "examples/effects.spx", "--effect", "clock.read"]);
    assert!(json.status.success());
    assert!(json.stderr.is_empty());
    let json = String::from_utf8(json.stdout).unwrap();
    assert_eq!(json, query::json(&result));
    assert_eq!(json.matches('\n').count(), 1);
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(value["schema"], query::SCHEMA_V1);
    assert_eq!(value["revision"], graph::revision(&program));
    assert_eq!(value["filters"]["effect"], "clock.read");
    assert_eq!(value["filters"]["name"], serde_json::Value::Null);
    assert_eq!(value["matches"][1]["calls"][0], "clock.logical_tick");
    assert_eq!(value["matches"][0]["called_by"][0], "app.main");
}

#[test]
fn project_query_finds_library_declarations_and_cross_file_callers_compactly() {
    let revision = calculator_revision();
    let filters = QueryFilters {
        id_prefix: Some("calculator.add".to_owned()),
        ..QueryFilters::default()
    };
    let result = query::run_project(&revision, &filters).unwrap();
    assert_eq!(result.project, "calculator");
    assert_eq!(result.project_revision, revision.project_revision());
    assert_eq!(result.graph_revision, revision.semantic_graph_digest());
    assert_eq!(result.matches.len(), 1);
    let found = &result.matches[0];
    assert_eq!(found.path, "src/core.spx");
    assert_eq!(found.module, "calculator.core");
    assert_eq!(
        found.source_revision,
        revision
            .sources()
            .iter()
            .find(|source| source.path() == "src/core.spx")
            .unwrap()
            .source_revision()
    );
    assert_eq!(found.found.entry.id, "calculator.add");
    assert!(found.found.calls.is_empty());
    assert_eq!(
        found.found.called_by,
        ["calculator.app.main", "calculator.tests.main"]
    );
    assert_eq!(
        query::project_text(&result),
        "src/core.spx\tfunction\tcalculator.add\tfn add(left: i64, right: i64) -> i64\n"
    );
    let json = query::project_json(&result);
    assert!(json.len() <= 1024);
    assert!(semaprax::agent_economics::lexical_tokens(&json) <= 256);
    assert!(json.len() * 8 < revision.semantic_graph().len());
    assert_eq!(json.matches('\n').count(), 1);
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(value["schema"], query::PROJECT_SCHEMA_V1);
    assert_eq!(value["matches"][0]["path"], "src/core.spx");
    assert_eq!(value["matches"][0]["location"], json!([4, 4, 50, 53]));
    assert_eq!(
        value["matches"][0]["called_by"],
        json!(["calculator.app.main", "calculator.tests.main"])
    );

    for selector in [
        "examples/calculator-project",
        "examples/calculator-project/semaprax.toml",
    ] {
        let output = cli(&[selector, "--id", "calculator.add", "--json"]);
        assert!(output.status.success(), "{output:?}");
        assert!(output.stderr.is_empty());
        assert_eq!(String::from_utf8(output.stdout).unwrap(), json);
    }

    let callers = cli(&["examples/calculator-project", "--calls", "calculator.add"]);
    assert!(callers.status.success());
    assert_eq!(
        String::from_utf8(callers.stdout).unwrap(),
        "src/app.spx\tfunction\tcalculator.app.main\tfn main() -> i64\n\
src/tests.spx\tfunction\tcalculator.tests.main\tfn main() -> i64\n"
    );

    // A call inside one source counts as one across sources does.
    let root = crate::calculator_project::calculator("query-same-source");
    let core = root.join("src/core.spx");
    let text = std::fs::read_to_string(&core).unwrap()
        + "\n@id(\"calculator.twice\")\nfn twice(value: i64) -> i64\n{\n    add(value, value)\n}\n";
    std::fs::write(&core, text).unwrap();
    let project = root.to_str().unwrap();
    let callers = cli(&[project, "--calls", "calculator.add"]);
    assert!(callers.status.success(), "{callers:?}");
    let callers = String::from_utf8(callers.stdout).unwrap();
    assert_eq!(callers.lines().count(), 3);
    assert!(callers.contains("src/core.spx\tfunction\tcalculator.twice\t"));
    let callees = cli(&[project, "--called-by", "calculator.twice"]);
    assert!(String::from_utf8(callees.stdout)
        .unwrap()
        .starts_with("src/core.spx\tfunction\tcalculator.add\t"));

    // Project support does not weaken the established standalone rule.
    let library_file = cli(&["examples/calculator-project/src/core.spx"]);
    assert_eq!(library_file.status.code(), Some(1));
    assert!(String::from_utf8(library_file.stderr)
        .unwrap()
        .contains("SPX-T105"));
}

#[test]
fn unknown_kinds_and_identities_fail_closed() {
    for (arguments, code) in [
        (
            &["examples/effects.spx", "--kind", "module"][..],
            "SPX-V211",
        ),
        (
            &["examples/effects.spx", "--kind", "function,typo"][..],
            "SPX-V211",
        ),
        (
            &["examples/effects.spx", "--calls", "app.missing"][..],
            "SPX-V212",
        ),
        (
            &["examples/effects.spx", "--called-by", "app.missing"][..],
            "SPX-V212",
        ),
    ] {
        let output = cli(arguments);
        assert_eq!(output.status.code(), Some(1), "{arguments:?}");
        assert!(output.stdout.is_empty(), "{arguments:?}");
        assert!(
            String::from_utf8(output.stderr).unwrap().contains(code),
            "{arguments:?}"
        );
    }
    for arguments in [
        &[][..],
        &["examples/effects.spx", "extra"][..],
        &["examples/effects.spx", "--name"][..],
        &["examples/effects.spx", "--unknown", "x"][..],
    ] {
        let output = cli(arguments);
        assert_eq!(output.status.code(), Some(2), "{arguments:?}");
        assert!(output.stdout.is_empty(), "{arguments:?}");
    }
    let missing = cli(&["examples/does-not-exist.spx"]);
    assert_eq!(missing.status.code(), Some(1));
    assert!(String::from_utf8(missing.stderr)
        .unwrap()
        .contains("SPX-I001"));
    let missing_project_id = cli(&[
        "examples/calculator-project",
        "--called-by",
        "calculator.missing",
    ]);
    assert_eq!(missing_project_id.status.code(), Some(1));
    assert!(String::from_utf8(missing_project_id.stderr)
        .unwrap()
        .contains("SPX-V212"));
}

/// R21 (issue #297 follow-on): `--kind session_protocol` selects the same
/// `session_protocol` entry `semaprax doc` renders, since both reuse
/// `doc::document`, and is otherwise an ordinary admitted kind (composes
/// with `--name`, produces no calls/callers).
const DECLARED_SESSION_PROTOCOL: &str =
    include_str!("../../src/session_protocol/tests/fixtures/declared.spx");

#[test]
fn kind_session_protocol_selects_the_declared_protocol_and_only_it() {
    let (program, comments) =
        semaprax::parse_with_comments(DECLARED_SESSION_PROTOCOL, Path::new("declared.spx"))
            .unwrap();
    assert!(!verify::verify(&program)
        .iter()
        .any(|item| item.severity.is_error()));
    let result = query::run(
        &program,
        &comments,
        &QueryFilters {
            kinds: vec!["session_protocol".to_owned()],
            ..QueryFilters::default()
        },
    )
    .unwrap();
    assert_eq!(ids(&result), ["fixture.session.transaction"]);
    let found = &result.matches[0];
    assert_eq!(found.entry.name, "fixture-transaction-v1");
    assert!(found
        .entry
        .signature
        .contains("session protocol \"fixture-transaction-v1\""));
    assert!(found.calls.is_empty());
    assert!(found.called_by.is_empty());

    let by_name = query::run(
        &program,
        &comments,
        &QueryFilters {
            kinds: vec!["session_protocol".to_owned()],
            name: Some("fixture-transaction".to_owned()),
            ..QueryFilters::default()
        },
    )
    .unwrap();
    assert_eq!(ids(&by_name), ["fixture.session.transaction"]);
    let none_by_wrong_name = query::run(
        &program,
        &comments,
        &QueryFilters {
            kinds: vec!["session_protocol".to_owned()],
            name: Some("no-such-protocol".to_owned()),
            ..QueryFilters::default()
        },
    )
    .unwrap();
    assert!(none_by_wrong_name.matches.is_empty());

    let path = crate::temp_source::write_named("declared.spx", DECLARED_SESSION_PROTOCOL);
    let output = command("query")
        .arg(path.as_os_str())
        .args(["--kind", "session_protocol"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("session_protocol\tfixture.session.transaction\t"));
}

/// R21 (issue #297 follow-on): a function's `follows session protocol "<id>"`
/// binding is queryable exactly the way an existing session-protocol fact
/// (for example a method's `Owner` fact, above) already is -- present on the
/// matched `Entry`'s `facts` once selected by the ordinary `--kind`/`--name`
/// filters, with no dedicated `follows` filter or JSON field of its own,
/// because `query::run` renders every entry directly from
/// `crate::doc::document`, which now carries the binding.
const FOLLOWS_SESSION_PROTOCOL: &str =
    include_str!("../../src/session_protocol/tests/fixtures/follows.spx");

#[test]
fn a_follows_binding_is_queryable_via_the_entrys_facts_like_any_other_session_protocol_fact() {
    let (program, comments) =
        semaprax::parse_with_comments(FOLLOWS_SESSION_PROTOCOL, Path::new("follows.spx")).unwrap();
    assert!(!verify::verify(&program)
        .iter()
        .any(|item| item.severity.is_error()));

    let functions = query::run(
        &program,
        &comments,
        &QueryFilters {
            kinds: vec!["function".to_owned()],
            ..QueryFilters::default()
        },
    )
    .unwrap();
    let main = functions
        .matches
        .iter()
        .find(|found| found.entry.id == "fixture.follows.main")
        .expect("the following function is a match");
    assert!(main
        .entry
        .facts
        .iter()
        .any(|fact| fact.label == "Follows" && fact.values == ["fixture.follows.protocol"]));
    for found in &functions.matches {
        if found.entry.id != "fixture.follows.main" {
            assert!(!found.entry.facts.iter().any(|fact| fact.label == "Follows"));
        }
    }

    let protocol = query::run(
        &program,
        &comments,
        &QueryFilters {
            kinds: vec!["session_protocol".to_owned()],
            ..QueryFilters::default()
        },
    )
    .unwrap();
    assert_eq!(protocol.matches.len(), 1);
    assert!(protocol.matches[0].entry.facts.iter().any(|fact| {
        fact.label == "Following functions" && fact.values == ["fixture.follows.main"]
    }));

    // `--name` still narrows a `follows`-carrying match exactly like any
    // other function.
    let by_name = query::run(
        &program,
        &comments,
        &QueryFilters {
            kinds: vec!["function".to_owned()],
            name: Some("main".to_owned()),
            ..QueryFilters::default()
        },
    )
    .unwrap();
    assert_eq!(ids(&by_name), ["fixture.follows.main"]);
}
