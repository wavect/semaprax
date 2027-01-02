//! A locked helper returns a window bounded by two caller offsets (#4221).
use crate::dependency_fixture::report;
use crate::image_project::ProjectFixture;
use crate::report_digest::domain_digest;
use crate::standalone_cli::{cli, stderr};
use semaprax::package_report_v2::verify_envelope;
use semaprax::project::ProjectProgram;
use serde_json::{json, Value};
use std::fs;

const PROVIDER: &str = r#"module acme.bytes;
@id("acme.bytes.window") fn view_window(packet: borrow Slice<u8>, first: usize, limit: usize) -> Slice<u8> {
    byte_range(packet, first, limit)
}
@id("acme.bytes.main") fn main() -> i64 {
    let owner = bytes_zeroed(3usize);
    let view = bytes_as_slice(owner);
    let low = 1usize;
    let high = 3usize;
    let part = view_window(view, low, high);
    i64_from_usize(byte_len(part))
}
"#;

/// The first two bytes of the packet are the window's offsets.
const API: &str = r#"module consumer.api;
use function @id("acme.bytes.window") from acme.bytes as select_remote;
@id("consumer.take") fn take(value: own Bytes) -> i64 { 0 }
@id("consumer.offset") fn offset(view: borrow Slice<u8>, index: usize) -> usize {
    match byte_get(view, index) { Option::Some { value: byte } => usize_from_u8(byte), Option::None {} => 0usize, }
}
@id("consumer.digit") fn digit(view: borrow Slice<u8>, index: usize) -> i64 {
    match byte_get(view, index) { Option::Some { value: byte } => i64_from_u8(byte), Option::None {} => -1, }
}
@id("consumer.total") fn total() -> i64 {
    let packet_raw = [2u8, 4u8, 7u8, 8u8];
    let other_raw = [1u8, 3u8];
    let packet = bytes_copy(array_as_slice(packet_raw));
    let other = bytes_copy(array_as_slice(other_raw));
    let frame = bytes_as_slice(packet);
    let start = offset(frame, 0usize);
    let end = offset(frame, 1usize);
    let body = select_remote(frame, start, end);
    let released = take(other);
    let value = digit(body, 0usize) * 10 + digit(body, 1usize);
    value + released + take(packet)
}
"#;

const APP: &str = r#"module consumer.app;
use function @id("consumer.total") from consumer.api as total;
@id("consumer.main") fn main() -> i64 { total() }
"#;

const TESTS: &str = r#"module consumer.tests;
use function @id("consumer.total") from consumer.api as total;
@id("consumer.tests.main") fn main() -> i64 { if total() == 78 { 0 } else { 1 } }
"#;

const MANIFEST: &str = r#"schema = "semaprax.manifest.v1"

[package]
name = "consumer"
version = "0.1.0"

[modules]
entry = "consumer.app"
sources = ["src/api.spx", "src/app.spx", "src/tests.spx"]
tests = ["consumer.tests"]

[exports]
web = ["consumer.main"]

[dependencies]
acme.bytes = "^1.0.0"

[dependency-sources]
acme.bytes = "vendor/bytes.json"
"#;

fn project(label: &str, api: &str) -> ProjectFixture {
    crate::dependency_fixture::project(
        label,
        "acme.bytes",
        "vendor/bytes.json",
        PROVIDER,
        MANIFEST,
        &[
            ("src/api.spx", api),
            ("src/app.spx", APP),
            ("src/tests.spx", TESTS),
        ],
    )
}

fn edited(from: &str, to: &str) -> String {
    assert_eq!(API.matches(from).count(), 1, "{from}");
    API.replace(from, to)
}

fn success(fixture: &ProjectFixture, args: &[&str]) -> Vec<u8> {
    let output = cli(fixture.path(), args);
    assert!(output.status.success(), "{args:?}: {}", stderr(&output));
    output.stdout
}

fn locked(label: &str, api: &str) -> ProjectFixture {
    let fixture = project(label, api);
    success(&fixture, &["lock", ".", "--write"]);
    success(&fixture, &["lock", ".", "--verify"]);
    fixture
}

fn window_facts() -> Value {
    json!([{"parameter": 1}, {"parameter": 2}])
}

/// Run the interpreter, C11 and Web builds. `Err` is a `byte_range` code.
fn assert_engines(fixture: &ProjectFixture, expected: Result<i64, u32>) {
    let root = fixture.path();
    let interpreted = cli(root, &["run", "."]);
    let binary = format!("app{}", std::env::consts::EXE_SUFFIX);
    let build = ["build", ".", "--target", "native", "-o", binary.as_str()];
    success(fixture, &build);
    let native = std::process::Command::new(root.join(binary))
        .output()
        .unwrap();
    success(fixture, &["build", ".", "--target", "web", "-o", "site"]);
    let script = r#"import { readFileSync } from "node:fs";
import { instantiateBytes, semanticStatus } from "./site/semaprax.js";
const { instance } = await instantiateBytes(readFileSync("site/app.wasm"));
let line;
try { line = String(instance.exports.semaprax_main()); } catch (error) {
  const status = semanticStatus(error);
  if (!status) throw error;
  line = `${status.domain_id} ${status.code}`;
}
console.log(line);
"#;
    let web = crate::program_main::node(root, script);
    match expected {
        Ok(value) => {
            let line = format!("{value}\n");
            for output in [&interpreted, &native] {
                assert!(output.status.success(), "{}", stderr(output));
                assert_eq!(output.stdout, line.as_bytes());
            }
            assert_eq!(web, line);
        }
        Err(code) => {
            for (output, status) in [
                (&interpreted, format!("semaprax.byte-range.v1/{code}")),
                (&native, "semaprax.byte-range.v1".to_owned()),
            ] {
                assert!(!output.status.success());
                assert!(output.stdout.is_empty());
                assert!(stderr(output).contains(&status), "{}", stderr(output));
            }
            assert_eq!(web, format!("semaprax.byte-range.v1 {code}\n"));
        }
    }
}

#[test]
fn locked_window_alias_follows_the_caller_offsets_on_each_engine() {
    let fixture = locked("locked-window", API);
    let joined: Value =
        serde_json::from_slice(&success(&fixture, &["graph", "--joined", "."])).unwrap();
    let graph = &joined["graph"];
    let views = graph["inline_views"]["views"].as_array().unwrap();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0]["id"], "acme.bytes.window");
    assert_eq!(views[0]["arity"], 3);
    assert_eq!(views[0]["input"], 0);
    assert_eq!(views[0]["range"], window_facts());

    let nodes = graph["nodes"].as_array().unwrap();
    assert!(nodes.iter().all(|n| n["id"] != "acme.bytes.window"));
    let total = nodes.iter().find(|n| n["id"] == "consumer.total").unwrap();
    let packet = total["body"]["statements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["binding"]["name"] == "packet")
        .unwrap();
    // The provider's own application is not reachable from the consumer.
    let calls = graph["inline_views"]["calls"].as_array().unwrap();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert_eq!(calls[0]["caller"], "consumer.total");
    assert_eq!(calls[0]["helper"], "acme.bytes.window");
    assert_eq!(calls[0]["input"], 0);
    assert_eq!(calls[0]["argument"], "frame");
    assert_eq!(calls[0]["range_steps"], 1);
    assert_eq!(calls[0]["root"], packet["binding"]["id"].as_str().unwrap());
    assert_engines(&fixture, Ok(78));

    // Swapping two names of the same type is a different locked program.
    let swapped = edited("frame, start, end", "frame, end, start");
    fixture.write_source("src/api.spx", &swapped);
    let stale = cli(fixture.path(), &["lock", ".", "--verify"]);
    assert!(!stale.status.success());
    assert!(stderr(&stale).contains("SPX-J123"), "{}", stderr(&stale));
}

#[test]
fn empty_and_invalid_windows_agree_across_engines() {
    // Both reads of an empty window miss, so it yields -1 * 10 - 1.
    let args = "frame, start, end";
    for (label, from, to, expected) in [
        ("window-empty", args, "frame, start, start", Ok(-11)),
        ("window-at-end", "[2u8, 4u8,", "[4u8, 4u8,", Ok(-11)),
        ("window-reversed", args, "frame, end, start", Err(1)),
        ("window-past-end", "[2u8, 4u8,", "[2u8, 5u8,", Err(2)),
    ] {
        assert_engines(&locked(label, &edited(from, to)), expected);
    }
}

#[test]
fn computed_offsets_are_refused_at_the_renamed_import() {
    for (label, args) in [
        ("window-literal", "frame, 2usize, end"),
        ("window-computed", "frame, start, end + 0usize"),
        ("window-call", "frame, offset(frame, 0usize), end"),
    ] {
        let fixture = project(label, &edited("frame, start, end", args));
        let errors = ProjectProgram::load(&fixture.manifest())
            .err()
            .expect("computed offset accepted");
        assert!(errors.iter().any(|e| e.code == "SPX-Y108"), "{errors:?}");
    }
}

#[test]
fn moving_the_packet_before_the_last_window_read_locates_both_sites() {
    let api = API
        .replace("take(packet)", "take(other)")
        .replacen("take(other)", "take(packet)", 1);
    let fixture = project("window-conflict", &api);
    let source = fs::read_to_string(fixture.path().join("src/api.spx")).unwrap();
    let errors = ProjectProgram::load(&fixture.manifest())
        .err()
        .expect("early transfer accepted");
    let error = errors
        .iter()
        .find(|e| e.code == "SPX-T265")
        .unwrap_or_else(|| panic!("{errors:?}"));
    assert!(error.path.as_deref().unwrap().ends_with("src/api.spx"));
    let moved = source.find("take(packet)").unwrap() + "take(".len();
    let span = error.span.unwrap();
    assert_eq!(span.start..span.end, moved..moved + "packet".len());
    let start = source.find("let body = select_remote(").unwrap() + "let ".len();
    assert!(
        error.shown_related().any(|loan| {
            loan.path.as_deref().unwrap().ends_with("src/api.spx")
                && (loan.span.start..loan.span.end) == (start..start + "body".len())
        }),
        "{error:?}"
    );
}

#[test]
fn package_report_binds_each_endpoint_to_its_parameter() {
    let fixture = ProjectFixture::new("window-report");
    fixture.write_source("views.spx", PROVIDER);
    let envelope = report(fixture.path().join("views.spx"));
    verify_envelope(&envelope).unwrap();
    let parsed: Value = serde_json::from_str(&envelope).unwrap();
    let payload = &parsed["payload"];
    assert_eq!(payload["exports"].as_array().unwrap().len(), 1);
    assert_eq!(payload["exports"][0]["stable_id"], "acme.bytes.main");
    assert_eq!(
        payload["unproven_exports"],
        json!([
            {"stable_id":"acme.bytes.window","name":"view_window","reason":"inline_byte_view",
             "arity":3,"input":0,"range":window_facts()}
        ])
    );
    let range = r#""range":[{"parameter":1},{"parameter":2}]"#;
    for (before, after) in [
        (r#""arity":3,"input":0"#, r#""arity":2,"input":0"#),
        (r#""arity":3,"input":0"#, r#""arity":3,"input":1"#),
        (range, r#""range":[{"parameter":2},{"parameter":1}]"#),
        (range, r#""range":[{"parameter":1},{"parameter":1}]"#),
        (range, r#""range":[{"parameter":0},{"parameter":2}]"#),
    ] {
        assert_forgery_rejected(&envelope, before, after);
    }
}

/// Edit one fact, recompute the digest and expect source replay to refuse it.
fn assert_forgery_rejected(envelope: &str, before: &str, after: &str) {
    let (header, body) = envelope.split_once("\"payload\":").unwrap();
    let payload = body.strip_suffix('}').unwrap();
    let digest =
        |text: &str| domain_digest(b"semaprax.package-report-v2.payload.v1\0", text.as_bytes());
    assert!(header.contains(&digest(payload)));
    assert_eq!(payload.matches(before).count(), 1, "{before}");
    let edited = payload.replace(before, after);
    assert_eq!(edited.len(), payload.len());
    let header = header.replace(&digest(payload), &digest(&edited));
    let forged = format!("{header}\"payload\":{edited}}}");
    let error = verify_envelope(&forged).unwrap_err();
    assert_eq!(error.code, "SPX-P403", "{after}");
    assert!(
        error.message.contains("does not exactly replay"),
        "{error:?}"
    );
}

const FACADE: &str = r#"@id("consumer.window") fn view_facade(data: borrow Slice<u8>, low: usize, high: usize) -> Slice<u8> {
    select_remote(data, low, high)
}
@id("consumer.outer") fn view_outer(data: borrow Slice<u8>, low: usize, high: usize) -> Slice<u8> {
    view_facade(data, low, high)
}
"#;

fn facade_api() -> String {
    API.replace(
        "@id(\"consumer.take\")",
        &format!("{FACADE}@id(\"consumer.take\")"),
    )
    .replace(
        "select_remote(frame, start, end)",
        "view_outer(frame, start, end)",
    )
}

#[test]
fn locked_window_forwarding_facade_preserves_range_owner_and_last_use() {
    let api = facade_api();
    let fixture = locked("locked-window-facade", &api);
    let joined: Value =
        serde_json::from_slice(&success(&fixture, &["graph", "--joined", "."])).unwrap();
    let graph = &joined["graph"];
    let views = graph["inline_views"]["views"].as_array().unwrap();
    for id in ["acme.bytes.window", "consumer.window", "consumer.outer"] {
        let view = views
            .iter()
            .find(|row| row["id"] == id)
            .unwrap_or_else(|| panic!("{id}: {views:?}"));
        assert_eq!(view["arity"], 3);
        assert_eq!(view["input"], 0);
        assert_eq!(view["range"], window_facts());
    }
    let total = graph["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == "consumer.total")
        .unwrap();
    let packet = total["body"]["statements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["binding"]["name"] == "packet")
        .unwrap();
    let call = graph["inline_views"]["calls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["caller"] == "consumer.total" && c["helper"] == "consumer.outer")
        .unwrap();
    assert_eq!(call["argument"], "frame");
    assert_eq!(call["root"], packet["binding"]["id"]);
    assert_eq!(call["range_steps"], 1);
    assert_engines(&fixture, Ok(78));

    let early =
        api.replace("take(packet)", "take(other)")
            .replacen("take(other)", "take(packet)", 1);
    fixture.write_source("src/api.spx", &early);
    let errors = ProjectProgram::load(&fixture.manifest())
        .err()
        .expect("early transfer accepted");
    assert!(errors.iter().any(|e| e.code == "SPX-T265"), "{errors:?}");

    let repeated = api.replace(
        "view_outer(frame, start, end)",
        "view_outer(frame, start, start)",
    );
    assert_engines(&locked("facade-empty", &repeated), Ok(-11));
    let reversed = api.replace(
        "view_outer(frame, start, end)",
        "view_outer(frame, end, start)",
    );
    assert_engines(&locked("facade-reversed", &reversed), Err(1));
}

#[test]
fn window_forwarding_report_replays_each_parameter_fact() {
    let fixture = ProjectFixture::new("window-forward-report");
    let wrapper = r#"@id("acme.bytes.forward") fn view_forward(data: borrow Slice<u8>, low: usize, high: usize) -> Slice<u8> {
    view_window(data, low, high)
}
"#;
    let source = PROVIDER.replace(
        "@id(\"acme.bytes.main\")",
        &format!("{wrapper}@id(\"acme.bytes.main\")"),
    );
    fixture.write_source("views.spx", &source);
    let envelope = report(fixture.path().join("views.spx"));
    verify_envelope(&envelope).unwrap();
    let parsed: Value = serde_json::from_str(&envelope).unwrap();
    let exports = parsed["payload"]["unproven_exports"].as_array().unwrap();
    for id in ["acme.bytes.window", "acme.bytes.forward"] {
        let view = exports.iter().find(|e| e["stable_id"] == id).unwrap();
        assert_eq!(view["arity"], 3);
        assert_eq!(view["input"], 0);
        assert_eq!(view["range"], window_facts());
    }
    let before = r#""name":"view_forward","reason":"inline_byte_view","arity":3,"input":0,"range":[{"parameter":1},{"parameter":2}]"#;
    let after = r#""name":"view_forward","reason":"inline_byte_view","arity":3,"input":0,"range":[{"parameter":2},{"parameter":1}]"#;
    assert_forgery_rejected(&envelope, before, after);
}

#[test]
fn facade_refuses_malformed_forwarded_parameters_even_when_unused() {
    for (label, replacement) in [
        ("swap", "select_remote(data, high, low)"),
        ("repeat", "select_remote(data, low, low)"),
        ("literal", "select_remote(data, 0usize, high)"),
        ("computed", "select_remote(data, low + 0usize, high)"),
        ("omitted", "select_remote(data, low)"),
    ] {
        let api = facade_api().replace("select_remote(data, low, high)", replacement);
        // Make the malformed facade unreachable from the application.
        let api = api.replace(
            "view_outer(frame, start, end)",
            "select_remote(frame, start, end)",
        );
        let fixture = project(&format!("facade-invalid-{label}"), &api);
        let errors = ProjectProgram::load(&fixture.manifest())
            .err()
            .expect("malformed forwarding accepted");
        assert!(
            errors.iter().any(|e| e.code == "SPX-Y107"),
            "{label}: {errors:?}"
        );
    }
    let wrong_type = facade_api()
        .replacen("high: usize", "high: i64", 1)
        .replace(
            "view_outer(frame, start, end)",
            "select_remote(frame, start, end)",
        );
    let fixture = project("facade-invalid-type", &wrong_type);
    let errors = ProjectProgram::load(&fixture.manifest())
        .err()
        .expect("wrong parameter type accepted");
    assert!(errors.iter().any(|e| e.code == "SPX-Y107"), "{errors:?}");
}
