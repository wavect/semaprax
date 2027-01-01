use super::default_prints;
use semaprax::{graph, parse};
use serde_json::Value;
use std::path::Path;

#[test]
fn inferred_owner_alias_preserves_nested_partial_moves() {
    const FIXTURE: &str = include_str!("../../../scripts/verification_audit/ownership/valid.spx");
    let (prefix, settle) = FIXTURE
        .split_once("fn settle(early: bool, packet: own Envelope) -> i64")
        .expect("settle declaration");
    let (body, main) = settle
        .split_once("@id(\"app.main\")")
        .expect("main declaration");
    assert_eq!(body.matches("    let left = ").count(), 1);
    let body = body
        .replace("packet.", "held.")
        .replace("    let left = ", "    let held = packet;\n    let left = ");
    let source = format!(
        "{prefix}fn settle(early: bool, packet: own Envelope) -> i64{body}@id(\"app.main\"){main}"
    );

    default_prints(&source, 82, "");

    let program = parse(&source, Path::new("inferred-place.spx")).expect("parse");
    let graph: Value =
        serde_json::from_str(&graph::to_json(&program).expect("graph")).expect("graph JSON");
    let settle = graph["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == "audit.settle")
        .expect("settle graph");
    let statements = settle["body"]["statements"].as_array().unwrap();
    let held = statements
        .iter()
        .find(|statement| statement["binding"]["name"] == "held")
        .expect("inferred binding");
    let root = held["binding"]["id"].as_str().unwrap();
    let packet = settle["params"][1]["id"].as_str().unwrap();
    assert_eq!(held["value"]["place"]["root"], packet);
    for (argument, side) in [
        (&statements[2]["value"]["args"][0], "audit.envelope.left"),
        (
            &settle["body"]["tail"]["else"]["statements"][1]["value"]["args"][0],
            "audit.envelope.right",
        ),
    ] {
        assert_eq!(argument["kind"], "place");
        assert_eq!(argument["place"]["root"], root);
        assert_eq!(
            argument["place"]["projections"],
            serde_json::json!([
                {"kind": "field", "field": side},
                {"kind": "field", "field": "audit.leaf.payload"}
            ])
        );
    }
}
