//! Returned views of sibling fields share a root but have distinct paths (#4182).
use super::{expand, format, graph, parse, Path, Value};
use serde_json::json;

fn program_with_fields() -> String {
    let fixture = include_str!("../../../../scripts/verification_audit/ownership/flat_helper.spx");
    let (shared, _) = fixture.split_once("@id(\"audit.settle\")").unwrap();
    let body = r#"@id("audit.second")
fn view_second(first: borrow Slice<u8>, second: borrow Slice<u8>) -> Slice<u8> { second }

@id("audit.tail")
fn view_tail(input: borrow Slice<u8>) -> Slice<u8> { byte_range(input, 1usize, 2usize) }

@id("audit.peek")
fn peek(view: borrow Slice<u8>) -> i64 {
    match byte_get(view, 0usize) {
        Option::Some { value: byte } => i64_from_u8(byte),
        Option::None {} => -1,
    }
}

@id("audit.combine")
fn combine(a: i64, b: i64) -> i64 { a * 10 + b }

@id("audit.settle")
fn settle(packet: own Envelope) -> i64 {
    let left = bytes_as_slice(packet.left.payload);
    let right = bytes_as_slice(packet.right.payload);
    let chosen = view_second(left, right);
    let alias = chosen;
    let view = view_tail(alias);
    tasks {
        let a = peek(view);
        let b = consume(packet.left.payload);
        let c = combine(a, b);
        join c
    }
}

@id("app.main")
fn main() -> i64 { settle(make()) + discard(make()) }
"#;
    [shared, body].concat()
}

#[test]
fn selected_field_survives_alias_range_and_sibling_task_transfer() {
    let right = program_with_fields();
    let left = right
        .replace("view_second(left, right)", "view_second(right, left)")
        .replace("1usize, 2usize", "0usize, 1usize")
        .replace(
            "consume(packet.left.payload)",
            "consume(packet.right.payload)",
        );
    let path = Path::new("records.spx");
    for (source, field, expected) in [(right, "right", 67), (left, "left", 75)] {
        let canonical = format::canonical(&parse(&source, path).unwrap());
        let parsed = parse(&canonical, path).unwrap();
        assert_eq!(format::canonical(&parsed), canonical);
        let document = graph::to_json(&parsed).unwrap();
        let ordinary: Value = serde_json::from_str(&document).unwrap();
        assert_eq!(ordinary["schema"], "semaprax.graph.v90");
        graph::verify_json(&parsed, &document).unwrap();
        assert_eq!(
            graph::to_legacy_json(&parsed).unwrap_err()[0].code,
            "SPX-G410"
        );
        assert!(graph::reject_evidence_schema("semaprax.graph.v90").is_err());
        let mut tampered = ordinary.clone();
        tampered["inline_views"]["calls"][1]["projections"][0] = json!(if field == "right" {
            "audit.envelope.left"
        } else {
            "audit.envelope.right"
        });
        let (prefix, _) = document.rsplit_once(",\"inline_views\":").unwrap();
        let forged = format!("{prefix},\"inline_views\":{}}}", tampered["inline_views"]);
        assert_eq!(
            graph::verify_json(&parsed, &forged).unwrap_err()[0].code,
            "SPX-G411"
        );
        let expansion = expand(&canonical, path).unwrap();
        let report: Value = serde_json::from_str(&expansion.report).unwrap();
        assert_eq!(report["graph"]["schema"], ordinary["schema"]);
        for facts in [&ordinary["inline_views"], &report] {
            let calls = facts["calls"].as_array().unwrap();
            assert_eq!(calls.len(), 2);
            assert_eq!(calls[0]["argument"], field);
            assert_eq!(calls[1]["argument"], "alias");
            assert!(calls[0]["root"].is_string());
            assert_eq!(calls[0]["root"], calls[1]["root"]);
            assert_ne!(calls[0]["result"], calls[1]["result"]);
            for (i, helper, binding) in [(0, "audit.second", "chosen"), (1, "audit.tail", "view")] {
                assert_eq!(calls[i]["helper"], helper);
                assert_eq!(calls[i]["binding"], binding);
                assert!(calls[i]["result"].is_string());
                assert_eq!(calls[i]["range_steps"], i);
                assert_eq!(
                    calls[i]["projections"],
                    json!([format!("audit.envelope.{field}"), "audit.leaf.payload"])
                );
            }
        }
        super::super::default_prints(&canonical, expected, "");
    }
}
