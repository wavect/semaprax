//! A locked helper and its local namesake select different byte owners (#4184).
use crate::image_project::ProjectFixture;
use crate::standalone_cli::{cli, stderr};
use semaprax::project::ProjectProgram;
use serde_json::Value;
use std::fs;

const PROVIDER: &str = r#"module acme.bytes;
@id("acme.bytes.pick") fn view_pick(a: borrow Slice<u8>, b: borrow Slice<u8>) -> Slice<u8> { b }
@id("acme.bytes.main") fn main() -> i64 {
    let first = bytes_zeroed(1usize);
    let second = bytes_zeroed(2usize);
    let left = bytes_as_slice(first);
    let right = bytes_as_slice(second);
    let chosen = view_pick(left, right);
    i64_from_usize(byte_len(chosen))
}
"#;

pub(super) const FORWARDING_PROVIDER: &str = r#"module acme.bytes;
@id("acme.bytes.pick") fn view_pick(a: borrow Slice<u8>, b: borrow Slice<u8>) -> Slice<u8> {
    view_swap(b, a)
}
@id("acme.bytes.swap") fn view_swap(x: borrow Slice<u8>, y: borrow Slice<u8>) -> Slice<u8> {
    view_tail(x)
}
@id("acme.bytes.tail") fn view_tail(bytes: borrow Slice<u8>) -> Slice<u8> {
    byte_range(bytes, 1usize, 2usize)
}
@id("acme.bytes.main") fn main() -> i64 {
    let first = bytes_zeroed(1usize);
    let second = bytes_zeroed(2usize);
    let left = bytes_as_slice(first);
    let right = bytes_as_slice(second);
    let chosen = view_pick(left, right);
    i64_from_usize(byte_len(chosen))
}
"#;

const API: &str = r#"module consumer.api;
use function @id("acme.bytes.pick") from acme.bytes as select_remote;
@id("consumer.pick") fn view_pick(a: borrow Slice<u8>, b: borrow Slice<u8>) -> Slice<u8> { a }
@id("consumer.take") fn take(value: own Bytes) -> i64 { 0 }
@id("consumer.digit") fn digit(view: borrow Slice<u8>) -> i64 {
    match byte_get(view, 0usize) { Option::Some { value: byte } => i64_from_u8(byte), Option::None {} => -1, }
}
@id("consumer.total") fn total() -> i64 {
    let first_raw = [3u8, 4u8];
    let second_raw = [7u8, 8u8];
    let first = bytes_copy(array_as_slice(first_raw));
    let second = bytes_copy(array_as_slice(second_raw));
    let left = bytes_as_slice(first);
    let right = bytes_as_slice(second);
    let local = view_pick(left, right);
    let remote = select_remote(left, right);
    let tens = digit(local);
    let released = take(first);
    let units = digit(remote);
    tens * 10 + units + released + take(second)
}
"#;

const APP: &str = r#"module consumer.app;
use function @id("consumer.total") from consumer.api as total;
@id("consumer.main") fn main() -> i64 { total() }
"#;

const TESTS: &str = r#"module consumer.tests;
use function @id("consumer.total") from consumer.api as total;
@id("consumer.tests.main") fn main() -> i64 { if total() == 37 { 0 } else { 1 } }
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
    with_provider(label, api, PROVIDER, TESTS)
}

fn with_provider(label: &str, api: &str, provider: &str, tests: &str) -> ProjectFixture {
    crate::dependency_fixture::project(
        label,
        "acme.bytes",
        "vendor/bytes.json",
        provider,
        MANIFEST,
        &[
            ("src/api.spx", api),
            ("src/app.spx", APP),
            ("src/tests.spx", tests),
        ],
    )
}

fn assert_origins(graph: &Value) {
    let nodes = graph["nodes"].as_array().unwrap();
    let total = nodes.iter().find(|n| n["id"] == "consumer.total").unwrap();
    let statements = total["body"]["statements"].as_array().unwrap();
    let calls = graph["inline_views"]["calls"].as_array().unwrap();
    for (helper, input, argument, owner) in [
        ("consumer.pick", 0, "left", "first"),
        ("acme.bytes.pick", 1, "right", "second"),
    ] {
        let call = calls
            .iter()
            .find(|c| c["caller"] == "consumer.total" && c["helper"] == helper)
            .unwrap_or_else(|| panic!("missing {helper} in {calls:?}"));
        let source = statements
            .iter()
            .find(|s| s["binding"]["name"] == owner)
            .unwrap();
        assert_eq!(call["input"], input);
        assert_eq!(call["argument"], argument);
        assert_eq!(call["root"], source["binding"]["id"].as_str().unwrap());
        assert!(nodes.iter().all(|n| n["id"] != helper));
    }
}

#[test]
fn locked_view_alias_and_local_namesake_keep_their_owners() {
    let fixture = project("locked-views", API);
    let root = fixture.path();
    let success = |args: &[&str]| {
        let output = cli(root, args);
        assert!(output.status.success(), "{args:?}: {}", stderr(&output));
        output.stdout
    };
    success(&["lock", ".", "--write"]);
    success(&["lock", ".", "--verify"]);
    let joined: Value = serde_json::from_slice(&success(&["graph", "--joined", "."])).unwrap();
    assert_origins(&joined["graph"]);
    assert_eq!(success(&["run", "."]), b"37\n");
    let binary = format!("app{}", std::env::consts::EXE_SUFFIX);
    success(&["build", ".", "--target", "native", "-o", &binary]);
    let native = std::process::Command::new(root.join(binary))
        .output()
        .unwrap();
    assert!(native.status.success(), "{}", stderr(&native));
    assert_eq!(native.stdout, b"37\n");
    success(&["build", ".", "--target", "web", "-o", "site"]);
    let script = r#"import { readFileSync } from "node:fs";
import { instantiateBytes } from "./site/semaprax.js";
const { instance } = await instantiateBytes(readFileSync("site/app.wasm"));
console.log(String(instance.exports.semaprax_main()));
"#;
    assert_eq!(crate::program_main::node(root, script), "37\n");

    // Both results now borrow second, so the transfer of first remains legal.
    let changed = API.replace("view_pick(left, right)", "view_pick(right, left)");
    fixture.write_source("src/api.spx", &changed);
    let stale = cli(root, &["lock", ".", "--verify"]);
    assert!(!stale.status.success());
    assert!(stderr(&stale).contains("SPX-J123"), "{}", stderr(&stale));

    // Restore the consumer and replace only the provider with a separately
    // verified subject of the same version. Its new origin invalidates the
    // early transfer, so rechecking must stop even before lock comparison.
    fixture.write_source("src/api.spx", API);
    let original = fs::read(root.join("semaprax.lock")).unwrap();
    let switched = PROVIDER.replace(" { b }", " { a }");
    assert_ne!(switched, PROVIDER);
    fixture.write_source("dependency.spx", &switched);
    let report = crate::dependency_fixture::report(root.join("dependency.spx"));
    let subject = crate::dependency_fixture::subject("acme.bytes", "1.0.0", &report, &[]);
    fs::write(root.join("vendor/bytes.json"), subject).unwrap();
    let changed = cli(root, &["lock", ".", "--verify"]);
    assert!(!changed.status.success());
    assert!(
        stderr(&changed).contains("SPX-T265"),
        "{}",
        stderr(&changed)
    );
    assert_eq!(fs::read(root.join("semaprax.lock")).unwrap(), original);
}

#[test]
fn taking_the_selected_owner_before_last_read_locates_both_consumer_sites() {
    let api = API
        .replace("take(second)", "take(first)")
        .replacen("take(first)", "take(second)", 1);
    let fixture = project("locked-views-conflict", &api);
    let source = fs::read_to_string(fixture.path().join("src/api.spx")).unwrap();
    let errors = ProjectProgram::load(&fixture.manifest())
        .err()
        .expect("early transfer accepted");
    let error = errors
        .iter()
        .find(|e| e.code == "SPX-T265")
        .unwrap_or_else(|| panic!("{errors:?}"));
    assert!(error.path.as_deref().unwrap().ends_with("src/api.spx"));
    let moved = source.find("take(second)").unwrap() + "take(".len();
    let span = error.span.unwrap();
    assert_eq!(span.start..span.end, moved..moved + "second".len());
    // A named local loan points at its binding, not the helper expression.
    let start = source
        .find("let remote = select_remote(left, right);")
        .unwrap()
        + "let ".len();
    let mut locations = error.shown_related();
    let loan = locations.next().expect("live view location");
    assert!(loan.path.as_deref().unwrap().ends_with("src/api.spx"));
    assert_eq!(
        loan.span.start..loan.span.end,
        start..start + "remote".len()
    );
    assert!(locations.next().is_none());
}

#[test]
fn locked_forwarding_helper_keeps_the_outer_origin_and_terminal_range() {
    let tests = TESTS.replace("== 37", "== 38");
    let fixture = with_provider("locked-forwarded-views", API, FORWARDING_PROVIDER, &tests);
    let success = |args: &[&str]| {
        let output = cli(fixture.path(), args);
        assert!(output.status.success(), "{args:?}: {}", stderr(&output));
        output.stdout
    };
    success(&["lock", ".", "--write"]);
    success(&["lock", ".", "--verify"]);
    let joined: Value = serde_json::from_slice(&success(&["graph", "--joined", "."])).unwrap();
    let graph = &joined["graph"];
    assert_origins(graph);
    let remote = graph["inline_views"]["calls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["caller"] == "consumer.total" && c["helper"] == "acme.bytes.pick")
        .unwrap();
    assert_eq!(remote["range_steps"], 1);
    // The local view reads 3. After moving first, the imported range reads 8.
    assert_eq!(success(&["run", "."]), b"38\n");
}

#[test]
fn locked_symbolic_end_preserves_origin_and_last_use() {
    let provider = FORWARDING_PROVIDER.replace(
        "byte_range(bytes, 1usize, 2usize)",
        "byte_range(bytes, 1usize, byte_len(bytes))",
    );
    let tests = TESTS.replace("== 37", "== 38");
    let fixture = with_provider("locked-symbolic-view", API, &provider, &tests);
    for args in [
        &["lock", ".", "--write"][..],
        &["lock", ".", "--verify"][..],
    ] {
        let output = cli(fixture.path(), args);
        assert!(output.status.success(), "{}", stderr(&output));
    }
    let output = cli(fixture.path(), &["graph", "--joined", "."]);
    assert!(output.status.success(), "{}", stderr(&output));
    let joined: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_origins(&joined["graph"]);
    let output = cli(fixture.path(), &["run", "."]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(output.stdout, b"38\n");

    let conflict =
        API.replace("take(second)", "take(first)")
            .replacen("take(first)", "take(second)", 1);
    fixture.write_source("src/api.spx", &conflict);
    let errors = ProjectProgram::load(&fixture.manifest())
        .err()
        .expect("early transfer accepted");
    assert!(errors.iter().any(|e| e.code == "SPX-T265"), "{errors:?}");
}
