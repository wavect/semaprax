use crate::dependency_fixture::report;
use crate::image_project::ProjectFixture;
use crate::report_digest::domain_digest;
use semaprax::package_report_v2::verify_envelope;
use serde_json::{json, Value};

const SOURCE: &str = r#"module test.views;

@id("views.alias")
fn view_choose(left: borrow Slice<u8>, right: borrow Slice<u8>) -> Slice<u8>
{
    right
}

@id("views.prefix")
fn view_prefix(left: borrow Slice<u8>, right: borrow Slice<u8>) -> Slice<u8>
{
    byte_range(left, 0usize, 1usize)
}

@id("views.identity")
fn identity<T>(value: T) -> T
{
    value
}

@id("views.main")
fn main() -> i64
{
    let left_raw = [1u8, 2u8];
    let right_raw = [3u8, 4u8];
    let left = bytes_copy(array_as_slice(left_raw));
    let right = bytes_copy(array_as_slice(right_raw));
    let left_view = bytes_as_slice(left);
    let right_view = bytes_as_slice(right);
    let selected = view_choose(left_view, right_view);
    let part = view_prefix(left_view, right_view);
    if byte_len(selected) == byte_len(part) { 0 } else { 1 }
}
"#;

#[test]
fn authenticated_views_follow_source_without_becoming_executable_exports() {
    let fixture = ProjectFixture::new("view-report");
    let path = fixture.path().join("views.spx");
    for (source, input) in [
        (SOURCE.to_owned(), 1),
        (SOURCE.replace("    right\n", "    left\n"), 0),
    ] {
        fixture.write_source("views.spx", &source);
        let envelope = report(&path);
        assert_eq!(report(&path), envelope);
        verify_envelope(&envelope).unwrap();
        let parsed: Value = serde_json::from_str(&envelope).unwrap();
        let payload = &parsed["payload"];
        assert_eq!(payload["exports"].as_array().unwrap().len(), 1);
        assert_eq!(payload["exports"][0]["stable_id"], "views.main");
        assert_eq!(
            payload["unproven_exports"],
            json!([
                {"stable_id":"views.alias","name":"view_choose","reason":"inline_byte_view",
                 "arity":2,"input":input,"range":null},
                {"stable_id":"views.identity","name":"identity","reason":"generic_function"},
                {"stable_id":"views.prefix","name":"view_prefix","reason":"inline_byte_view",
                 "arity":2,"input":0,"range":[0,1]}
            ])
        );
    }
}

#[test]
fn recomputed_digest_cannot_authorize_an_edited_view_origin() {
    let fixture = ProjectFixture::new("view-report-tamper");
    fixture.write_source("views.spx", SOURCE);
    let envelope = report(fixture.path().join("views.spx"));
    assert_origin_forgery_rejected(&envelope, "[0,1]", "[0,2]");
}

#[test]
fn forwarded_view_report_authenticates_the_composed_input_and_range() {
    let fixture = ProjectFixture::new("view-report-forwarding");
    fixture.write_source("views.spx", crate::returned_views::FORWARDING_PROVIDER);
    let envelope = report(fixture.path().join("views.spx"));
    verify_envelope(&envelope).unwrap();
    let parsed: Value = serde_json::from_str(&envelope).unwrap();
    let payload = &parsed["payload"];
    assert_eq!(payload["exports"].as_array().unwrap().len(), 1);
    assert_eq!(payload["exports"][0]["stable_id"], "acme.bytes.main");
    assert_eq!(
        payload["unproven_exports"],
        json!([
            {"stable_id":"acme.bytes.pick","name":"view_pick","reason":"inline_byte_view",
             "arity":2,"input":1,"range":[1,2]},
            {"stable_id":"acme.bytes.swap","name":"view_swap","reason":"inline_byte_view",
             "arity":2,"input":0,"range":[1,2]},
            {"stable_id":"acme.bytes.tail","name":"view_tail","reason":"inline_byte_view",
             "arity":1,"input":0,"range":[1,2]}
        ])
    );
    // The outer declaration sorts first. Leave both callees unchanged.
    assert_origin_forgery_rejected(&envelope, "[1,2]", "[0,2]");
}

#[test]
fn nested_view_report_replays_each_relative_range_in_order() {
    let fixture = ProjectFixture::new("view-report-nested");
    let source = crate::returned_views::FORWARDING_PROVIDER.replace(
        "view_swap(b, a)",
        "byte_range(view_swap(b, a), 0usize, 1usize)",
    );
    fixture.write_source("views.spx", &source);
    let envelope = report(fixture.path().join("views.spx"));
    verify_envelope(&envelope).unwrap();
    let parsed: Value = serde_json::from_str(&envelope).unwrap();
    assert_eq!(
        parsed["payload"]["unproven_exports"][0],
        json!({"stable_id":"acme.bytes.pick","name":"view_pick","reason":"inline_byte_view",
               "arity":2,"input":1,"ranges":[[1,2],[0,1]]})
    );
    for forged in ["[[0,2],[0,1]]", "[[1,2],[0,0]]", "[[0,1],[1,2]]"] {
        assert_payload_forgery_rejected(&envelope, "[[1,2],[0,1]]", forged);
    }
}

fn assert_origin_forgery_rejected(envelope: &str, range: &str, forged_range: &str) {
    assert_payload_forgery_rejected(envelope, "\"input\":1", "\"input\":0");
    assert_payload_forgery_rejected(
        envelope,
        &format!("\"range\":{range}"),
        &format!("\"range\":{forged_range}"),
    );
}

fn assert_payload_forgery_rejected(envelope: &str, before: &str, after: &str) {
    let (header, body) = envelope.split_once("\"payload\":").unwrap();
    let payload = body.strip_suffix('}').unwrap();
    let digest =
        |text: &str| domain_digest(b"semaprax.package-report-v2.payload.v1\0", text.as_bytes());
    assert!(header.contains(&digest(payload)));
    let edited = payload.replacen(before, after, 1);
    assert_ne!(edited, payload);
    assert_eq!(edited.len(), payload.len());
    let header = header.replace(&digest(payload), &digest(&edited));
    let forged = format!("{header}\"payload\":{edited}}}");
    let error = verify_envelope(&forged).unwrap_err();
    assert_eq!(error.code, "SPX-P403");
    assert!(
        error.message.contains("does not exactly replay"),
        "{error:?}"
    );
}

#[test]
fn symbolic_end_report_replays_direct_and_nested_ranges() {
    let fixture = ProjectFixture::new("view-report-symbolic-end");
    let source = crate::returned_views::FORWARDING_PROVIDER
        .replace(
            "byte_range(bytes, 1usize, 2usize)",
            "byte_range(bytes, 1usize, byte_len(bytes))",
        )
        .replace(
            "view_swap(b, a)",
            "byte_range(view_swap(b, a), 0usize, 2usize)",
        );
    fixture.write_source("views.spx", &source);
    let path = fixture.path().join("views.spx");
    let checked = semaprax::check(&source, &path).unwrap();
    let canonical = semaprax::format::canonical(&checked);
    let round_trip = semaprax::check(&canonical, &path).unwrap();
    assert_eq!(semaprax::format::canonical(&round_trip), canonical);
    let graph: Value = serde_json::from_str(&semaprax::graph::to_json(&checked).unwrap()).unwrap();
    let views = graph["inline_views"]["views"].as_array().unwrap();
    let pick = views.iter().find(|v| v["id"] == "acme.bytes.pick").unwrap();
    let tail = views.iter().find(|v| v["id"] == "acme.bytes.tail").unwrap();
    assert_eq!(pick["ranges"], json!([[1, "byte_len"], [0, 2]]));
    assert_eq!(tail["range"], json!([1, "byte_len"]));
    let zero = source.replace(
        "byte_range(bytes, 1usize, byte_len(bytes))",
        "byte_range(bytes, 0usize, byte_len(bytes))",
    );
    semaprax::check(&zero, &path).unwrap();
    let envelope = report(&path);
    verify_envelope(&envelope).unwrap();
    let parsed: Value = serde_json::from_str(&envelope).unwrap();
    let exports = parsed["payload"]["unproven_exports"].as_array().unwrap();
    assert_eq!(exports[0]["ranges"], json!([[1, "byte_len"], [0, 2]]));
    assert_eq!(exports[2]["range"], json!([1, "byte_len"]));
    assert_payload_forgery_rejected(&envelope, "\"byte_len\"", "\"byte_end\"");
    assert_payload_forgery_rejected(
        &envelope,
        "[[1,\"byte_len\"],[0,2]]",
        "[[0,\"byte_len\"],[0,2]]",
    );
    assert_payload_forgery_rejected(
        &envelope,
        "[[1,\"byte_len\"],[0,2]]",
        "[[1,\"byte_len\"],[0,1]]",
    );
}
