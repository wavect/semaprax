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
    let (header, body) = envelope.split_once("\"payload\":").unwrap();
    let payload = body.strip_suffix('}').unwrap();
    let digest =
        |text: &str| domain_digest(b"semaprax.package-report-v2.payload.v1\0", text.as_bytes());
    assert!(header.contains(&digest(payload)));
    for (before, after) in [
        ("\"input\":1", "\"input\":0"),
        ("\"range\":[0,1]", "\"range\":[0,2]"),
    ] {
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
}
